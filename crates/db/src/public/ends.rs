//! How public links end other than by somebody's hand.
//!
//! There is one rule for when a link is good, `good_links_cte!`, and what is not good any more is taken away for good, with
//! a line in the log. So a link never comes back when its page leaves the trash, or its keeper returns. **No function that
//! takes something away has to think of this.** The rule is applied:
//!
//! - at the end of every transaction of a workspace that has something to announce by which somebody may be able to do
//!   less ([`may_end_links`]). Whoever writes has to announce that anyway, or open pages would stay open;
//! - when a visitor shows the secret of a link that is not good, and when the people of a workspace look at their links
//!   ([`Db::end_dead_links_of`]);
//! - once an hour, for all.
//!
//! An account is disabled, and gets a new password, outside of any workspace. That ends its links by itself
//! ([`end_links_of`]).

use std::time::Duration;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, PageId, UserId, WorkspaceId};

use super::shown::good_links_cte;
use crate::access::as_person;
use crate::audit::{LinkEnd, record_apart};
use crate::once::Unnamed;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, PageSet, Refusal, WorkspaceAudit, WorkspaceSignal};

/// How long somebody who only reads waits until a dead link is taken away. It opens nothing meanwhile.
const LIMIT: Duration = Duration::from_secs(3);

/// Whether somebody may have less access after a change that announces these, or a page may be gone.
pub(crate) fn may_end_links(signals: &[WorkspaceSignal]) -> bool {
    signals.iter().any(|signal| match signal {
        WorkspaceSignal::MembersChanged
        | WorkspaceSignal::AccessChanged(_)
        | WorkspaceSignal::SpacesChanged(_)
        | WorkspaceSignal::Pages(PageSet::Disappeared { .. }) => true,
        WorkspaceSignal::Pages(PageSet::Changed { before, after, .. }) => before != after,
        WorkspaceSignal::Pages(PageSet::Appeared { .. })
        | WorkspaceSignal::WorkspaceChanged
        // Its links go with its members, and its log goes too.
        | WorkspaceSignal::WorkspaceDeleted
        | WorkspaceSignal::BodyProjected(_)
        | WorkspaceSignal::FavoritesChanged(_)
        | WorkspaceSignal::TagsChanged(_)
        | WorkspaceSignal::TokenEnded(_) => false,
    })
}

/// The links of a workspace that are not good, with the page of each and why. Each keeper takes a question of their
/// own, because the rule for access is about one person.
async fn dead_links(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
) -> Result<Vec<(Uuid, Uuid, LinkEnd)>, DbError> {
    let keepers: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT kept_by FROM public_links WHERE workspace_id = $1")
            .bind(workspace.0)
            .fetch_all(&mut *conn)
            .await?;
    let mut dead = Vec::new();
    for keeper in keepers.into_iter().map(UserId) {
        let sql = concat!(
            good_links_cte!(),
            " SELECT l.id, l.page_id, coalesce(l.ends_at <= now(), FALSE) AS is_over,
                     coalesce(p.trashed_at IS NOT NULL, TRUE) AS is_trashed,
                     coalesce(u.disabled_at IS NOT NULL, TRUE) AS is_disabled
                FROM public_links l
                LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
                LEFT JOIN users u ON u.id = l.kept_by
               WHERE l.workspace_id = $1 AND l.kept_by = $2 AND NOT EXISTS (SELECT 1 FROM good WHERE good.id = l.id)"
        );
        let found: Vec<(Uuid, Uuid, bool, bool, bool)> =
            as_person(sql, workspace, keeper, AccessLevel::Full)
                .fetch_all(&mut *conn)
                .await?;
        dead.extend(
            found
                .into_iter()
                .map(|(link, page, is_over, is_trashed, is_disabled)| {
                    let why = match (is_over, is_trashed, is_disabled) {
                        (true, _, _) => LinkEnd::Expired,
                        (false, true, _) => LinkEnd::PageTrashed,
                        (false, false, true) => LinkEnd::KeeperDisabled,
                        (false, false, false) => LinkEnd::KeeperLostAccess,
                    };
                    (link, page, why)
                }),
        );
    }
    Ok(dead)
}

/// Takes away the links of a workspace that are not good, and returns the line for the log of each. The caller holds the
/// workspace's lock, so that nobody gives anything back meanwhile.
pub(crate) async fn end_dead_links(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
) -> Result<Vec<WorkspaceAudit<'static>>, DbError> {
    let dead = dead_links(conn, workspace).await?;
    if dead.is_empty() {
        return Ok(Vec::new());
    }
    let ids: Vec<Uuid> = dead.iter().map(|(link, ..)| *link).collect();
    sqlx::query("DELETE FROM public_links WHERE workspace_id = $1 AND id = ANY($2)")
        .bind(workspace.0)
        .bind(ids)
        .execute(conn)
        .await?;
    let ended = dead.into_iter().map(|(_, page, why)| {
        let page = PageId(page);
        WorkspaceAudit::PublicLinkEnded { page, why }
    });
    Ok(ended.collect())
}

/// Writes down that somebody has ended the links of these pages.
pub(super) async fn log_ends(
    tx: &mut WorkspaceTx,
    pages: Vec<Uuid>,
    why: LinkEnd,
) -> Result<(), DbError> {
    for page in pages.into_iter().map(PageId) {
        tx.audit(&WorkspaceAudit::PublicLinkEnded { page, why })
            .await?;
    }
    Ok(())
}

/// Ends the links that `user` keeps in any workspace. Like the end of their invites, this holds no lock of a workspace:
/// it must not wait for one that is busy. Call it when the account is locked and its sessions are gone, so that nobody
/// can make another link in its name.
pub(crate) async fn end_links_of(
    conn: &mut PgConnection,
    user: UserId,
    why: LinkEnd,
    actor: Option<UserId>,
) -> Result<(), DbError> {
    let ended: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "DELETE FROM public_links WHERE kept_by = $1 RETURNING workspace_id, page_id",
    )
    .bind(user.0)
    .fetch_all(&mut *conn)
    .await?;
    for (workspace, page) in ended {
        let page = PageId(page);
        let entry = WorkspaceAudit::PublicLinkEnded { page, why };
        record_apart(conn, WorkspaceId(workspace), &entry, actor).await?;
    }
    Ok(())
}

impl Db {
    /// Takes away the links of a workspace that are not good, if there are any. It looks without the lock first, so
    /// that nobody waits for one if there is nothing to do.
    async fn end_dead_links_now(&self, workspace: WorkspaceId) -> Result<u64, DbError> {
        let mut conn = self.pool.acquire().await?;
        let is_well = dead_links(&mut conn, workspace).await?.is_empty();
        drop(conn);
        if is_well {
            return Ok(0);
        }
        let mut tx = match self.write_as_invitee(workspace, Unnamed::Machine).await {
            // It was deleted meanwhile, and its links with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(0),
            tx => tx?,
        };
        let ended = end_dead_links(tx.conn(), workspace).await?;
        for entry in &ended {
            record_apart(tx.conn(), workspace, entry, None).await?;
        }
        tx.commit().await?;
        Ok(ended.len().try_into().unwrap_or(u64::MAX))
    }

    /// The same for somebody who only wants to read, and must not wait for long or fail because of it.
    pub(super) async fn end_dead_links_of(&self, workspace: WorkspaceId) {
        let ending = tokio::time::timeout(LIMIT, self.end_dead_links_now(workspace)).await;
        let failure = match ending {
            Ok(Ok(_)) => return,
            Ok(Err(error)) => anyhow::Error::from(error),
            Err(elapsed) => elapsed.into(),
        };
        tracing::warn!(error = ?failure, "a public link that opens nothing any more is not taken away yet");
    }

    /// The same for every workspace. Returns how many links it were.
    pub(crate) async fn end_all_dead_links(&self) -> Result<u64, DbError> {
        let workspaces: Vec<Uuid> =
            sqlx::query_scalar("SELECT DISTINCT workspace_id FROM public_links")
                .fetch_all(&self.pool)
                .await?;
        let mut ended = 0;
        for workspace in workspaces.into_iter().map(WorkspaceId) {
            ended += self.end_dead_links_now(workspace).await?;
        }
        Ok(ended)
    }
}
