//! How public links end other than by somebody's hand.
//!
//! There is one rule for when a link is good, `good_links_cte!`, and what is not good any more is taken away for good, with
//! a line in the log. So a link never comes back when its page leaves the trash, or its keeper returns. **No function that
//! takes something away has to think of this.** The rule is applied:
//!
//! - at the end of every transaction of a workspace that has something to announce by which somebody may be able to do
//!   less ([`may_end_links`]). Whoever writes has to announce that anyway, or open pages would stay open;
//! - when a visitor shows the secret of a link that is not good, and before somebody changes a link
//!   ([`Db::end_dead_links_of`]). A list only leaves such links out ([`Db::dead_links_in`]);
//! - at the moment at which the time of a link is over (`due.rs`);
//! - once an hour, for all.
//!
//! An account is disabled, and gets a new password, outside of any workspace. That ends its links by itself
//! ([`end_links_of`]), and each workspace is looked at once more with its lock (`due.rs`).
//!
//! **One kind of link rests and does not end:** that of somebody whom the sign-in provider has let go
//! (`users.disabled_by_provider`). It opens nothing, because it is not good, and it is good again when they are back.
//! The provider can be wrong, and then nobody's word had ended anything. If an admin disables the account by hand,
//! its keeper loses their full access to the page in any way, or the page goes, it ends like any other. A page that has one still counts as public wherever that is
//! asked (`shows_page_cte!`): whoever puts a page below it is asked now, because nobody is when the link wakes.
//!
//! Whichever way a link ends, the readers of the pages that it showed are told to read them again, also when another
//! link of its page goes on showing them: nobody here asks what the other links show (`marks.rs` says why). A page
//! can have several links, each with a keeper of its own: the rule is asked of each link, and one of them ends
//! without the others.

use std::time::Duration;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, PageId, PublicReach, UserId, WorkspaceId};

use super::due::Ended;
use super::marks::marks_changed;
use super::shown::good_links_cte;
use crate::access::{as_person, has_level};
use crate::audit::{LinkEnd, record_apart};
use crate::codec::decode;
use crate::once::Unnamed;
use crate::steps::{in_time, statement};
use crate::write::{WorkspaceTx, WriteTx};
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
        | WorkspaceSignal::InboxChanged(_)
        | WorkspaceSignal::TagsChanged(_)
        | WorkspaceSignal::SearchedAnew(_)
        | WorkspaceSignal::SearchedLater(_)
        | WorkspaceSignal::Values { .. }
        | WorkspaceSignal::PropertiesChanged { .. }
        | WorkspaceSignal::TokenEnded(_) => false,
    })
}

/// A link that is not good, with what it showed and why it is not.
struct Dead {
    link: Uuid,
    shown: (PageId, PublicReach),
    why: LinkEnd,
}

/// What became of links that were taken away.
#[derive(Debug, Default)]
pub(crate) struct TakenAway {
    /// A line for the log of the workspace, for each.
    pub(crate) log: Vec<WorkspaceAudit<'static>>,
    /// What the readers of the pages that they showed are told. The caller announces it with its commit.
    pub(crate) signals: Vec<WorkspaceSignal>,
}

/// The links of a workspace that are not good. Each keeper takes a question of their own, because the rule for
/// access is about one person.
async fn dead_links(conn: &mut PgConnection, workspace: WorkspaceId) -> Result<Vec<Dead>, DbError> {
    let keepers: Vec<Uuid> =
        sqlx::query_scalar("SELECT DISTINCT kept_by FROM public_links WHERE workspace_id = $1")
            .bind(workspace.0)
            .fetch_all(&mut *conn)
            .await?;
    let mut dead = Vec::new();
    for keeper in keepers.into_iter().map(UserId) {
        let sql = concat!(
            good_links_cte!("TRUE"),
            " SELECT l.id, l.page_id, l.shows, coalesce(l.ends_at <= now(), FALSE) AS is_over,
                     coalesce(p.trashed_at IS NOT NULL, TRUE) AS is_trashed,
                     coalesce(u.disabled_at IS NOT NULL AND NOT u.disabled_by_provider, TRUE) AS is_disabled
                FROM public_links l
                LEFT JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
                LEFT JOIN users u ON u.id = l.kept_by
               WHERE l.workspace_id = $1 AND l.kept_by = $2
                 AND NOT (coalesce(u.disabled_by_provider, FALSE) AND coalesce(l.ends_at > now(), TRUE)
                          AND coalesce(p.trashed_at IS NULL, FALSE)
                          AND ",
            has_level!("p.access_list_id", "40"),
            ") AND l.id NOT IN (SELECT id FROM good)"
        );
        let found: Vec<(Uuid, Uuid, String, bool, bool, bool)> =
            as_person(sql, workspace, keeper, AccessLevel::Full)
                .fetch_all(&mut *conn)
                .await?;
        for (link, page, shows, is_over, is_trashed, is_disabled) in found {
            let why = match (is_over, is_trashed, is_disabled) {
                (true, _, _) => LinkEnd::Expired,
                (false, true, _) => LinkEnd::PageTrashed,
                (false, false, true) => LinkEnd::KeeperDisabled,
                (false, false, false) => LinkEnd::KeeperLostAccess,
            };
            let shown = (PageId(page), decode(shows.as_str())?);
            dead.push(Dead { link, shown, why });
        }
    }
    Ok(dead)
}

/// Takes away the links of a workspace that are not good, and returns what the caller has to write down and to
/// announce. The caller holds the workspace's lock, so that nobody gives anything back meanwhile.
pub(crate) async fn end_dead_links(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
) -> Result<TakenAway, DbError> {
    let dead = dead_links(conn, workspace).await?;
    if dead.is_empty() {
        return Ok(TakenAway::default());
    }
    let ids: Vec<Uuid> = dead.iter().map(|dead| dead.link).collect();
    sqlx::query("DELETE FROM public_links WHERE workspace_id = $1 AND id = ANY($2)")
        .bind(workspace.0)
        .bind(ids)
        .execute(&mut *conn)
        .await?;
    let shown: Vec<_> = dead.iter().map(|dead| dead.shown).collect();
    let log = dead.into_iter().map(|Dead { shown, why, .. }| {
        let (page, _) = shown;
        WorkspaceAudit::PublicLinkEnded { page, why }
    });
    // A link that was over already showed nothing any more. It is told like the others, because nobody was told
    // when its date came.
    Ok(TakenAway {
        log: log.collect(),
        signals: marks_changed(conn, workspace, &shown).await?,
    })
}

/// Writes down that somebody has ended these links, each with its page and what it showed, and tells the readers
/// of all that they showed.
pub(super) async fn log_ends(
    tx: &mut WorkspaceTx,
    ended: Vec<(Uuid, String)>,
    why: LinkEnd,
) -> Result<(), DbError> {
    let mut shown = Vec::with_capacity(ended.len());
    for (page, shows) in ended {
        let page = PageId(page);
        shown.push((page, decode(shows.as_str())?));
        tx.audit(&WorkspaceAudit::PublicLinkEnded { page, why })
            .await?;
    }
    tx.tell_marks(&shown).await
}

/// Ends the links that `user` keeps in any workspace. Like the end of their invites, this holds no lock of a workspace:
/// it must not wait for one that is busy. Call it when the account is locked and its sessions are gone, so that nobody
/// can make another link in its name.
///
/// Which pages a link showed is read without that lock too. That decides nothing: a page that is put below at this
/// moment is announced as public by whoever puts it there, and as public no more by the second look, which waits for them
/// (`due.rs`). And whether another link of the page goes on showing it is not
/// asked at all: somebody may be making, changing or ending that one at this moment, so every link that ends
/// here is told.
pub(crate) async fn end_links_of(
    tx: &mut WriteTx,
    user: UserId,
    why: LinkEnd,
    actor: Option<UserId>,
) -> Result<(), DbError> {
    let ended: Vec<(Uuid, Uuid, String)> = sqlx::query_as(
        "DELETE FROM public_links WHERE kept_by = $1 RETURNING workspace_id, page_id, shows",
    )
    .bind(user.0)
    .fetch_all(tx.conn())
    .await?;
    let mut shown = Ended::new();
    for (workspace, page, shows) in ended {
        let (workspace, page) = (WorkspaceId(workspace), PageId(page));
        let entry = WorkspaceAudit::PublicLinkEnded { page, why };
        record_apart(tx.conn(), workspace, &entry, actor).await?;
        let shown = shown.entry(workspace).or_default();
        shown.insert((page, decode(shows.as_str())?));
    }
    for (workspace, shown) in &shown {
        let links: Vec<_> = shown.iter().copied().collect();
        for signal in marks_changed(tx.conn(), *workspace, &links).await? {
            tx.signal_in(*workspace, signal);
        }
    }
    tx.look_again_at_links(shown);
    Ok(())
}

impl Db {
    /// Takes away the links of a workspace that are not good, if there are any. It looks without the lock first, so
    /// that nobody waits for one if there is nothing to do.
    pub(super) async fn end_dead_links_now(&self, workspace: WorkspaceId) -> Result<u64, DbError> {
        if self.dead_links_in(workspace).await?.is_empty() {
            return Ok(0);
        }
        self.take_dead_links(workspace, &[]).await
    }

    /// The links of a workspace that are not good, for a list that leaves them out. It takes none away: whoever only reads
    /// changes nothing.
    pub(super) async fn dead_links_in(&self, workspace: WorkspaceId) -> Result<Vec<Uuid>, DbError> {
        let mut conn = self.pool.acquire().await?;
        let dead = dead_links(&mut conn, workspace).await?;
        Ok(dead.into_iter().map(|dead| dead.link).collect())
    }

    /// Takes away the links that are not good, with the lock of the workspace, and tells the readers of all that these
    /// showed, and of what the links `gone` show now, which others have taken away before.
    pub(super) async fn take_dead_links(
        &self,
        workspace: WorkspaceId,
        gone: &[(PageId, PublicReach)],
    ) -> Result<u64, DbError> {
        let mut tx = match self.write_as_invitee(workspace, Unnamed::Machine).await {
            // It was deleted meanwhile, and its links with it.
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(0),
            tx => tx?,
        };
        let TakenAway { log, signals } = end_dead_links(tx.conn(), workspace).await?;
        for entry in &log {
            record_apart(tx.conn(), workspace, entry, None).await?;
        }
        let gone = marks_changed(tx.conn(), workspace, gone).await?;
        for signal in signals.into_iter().chain(gone) {
            tx.signal(signal);
        }
        tx.commit().await?;
        Ok(log.len().try_into().unwrap_or(u64::MAX))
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
        let workspaces = sqlx::query_scalar("SELECT DISTINCT workspace_id FROM public_links");
        let workspaces: Vec<Uuid> = statement(workspaces.fetch_all(&self.pool)).await?;
        let mut ended = 0;
        for workspace in workspaces.into_iter().map(WorkspaceId) {
            ended += in_time(self.end_dead_links_now(workspace)).await?;
        }
        Ok(ended)
    }
}
