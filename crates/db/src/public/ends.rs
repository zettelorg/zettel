//! How public links end other than by somebody's hand. What they rest on is looked at by every request as well
//! (`shown.rs`), so none of this decides whether a link opens anything. It takes the row away, so that a link that
//! has ended does not come back when its page leaves the trash or its keeper returns, and it writes the line in
//! the log.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, PageId, UserId, WorkspaceId};

use crate::access::{as_person, readable_cte};
use crate::audit::{LinkEnd, record_apart};
use crate::write::WorkspaceTx;
use crate::{DbError, Readers, WorkspaceAudit};

/// Writes down that the links of these pages have ended.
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

/// Ends the links of pages that are in the trash.
pub(crate) async fn end_links_in_trash(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    let ended = sqlx::query_scalar(
        "DELETE FROM public_links l USING pages p
          WHERE l.workspace_id = $1 AND p.workspace_id = $1 AND p.id = l.page_id AND p.trashed_at IS NOT NULL
         RETURNING l.page_id",
    )
    .bind(tx.scope().workspace_id().0)
    .fetch_all(tx.conn())
    .await?;
    log_ends(tx, ended, LinkEnd::PageTrashed).await
}

/// Ends the links that `keepers` keep and could not make any more. Each takes a question of its own, so ask only
/// about those whom a change can have touched.
async fn end_lost(tx: &mut WorkspaceTx, keepers: Vec<Uuid>) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    for keeper in keepers.into_iter().map(UserId) {
        let sql = concat!(
            readable_cte!(),
            "DELETE FROM public_links l
              WHERE l.workspace_id = $1 AND l.kept_by = $2 AND NOT EXISTS (
                SELECT 1 FROM pages p JOIN readable r ON r.id = p.access_list_id
                 WHERE p.workspace_id = $1 AND p.id = l.page_id AND r.level = 40)
             RETURNING l.page_id"
        );
        let ended: Vec<(Uuid,)> = as_person(sql, workspace, keeper, AccessLevel::Full)
            .fetch_all(tx.conn())
            .await?;
        let ended = ended.into_iter().map(|(page,)| page).collect();
        log_ends(tx, ended, LinkEnd::KeeperLostAccess).await?;
    }
    Ok(())
}

/// The same after a change to members, roles or groups, which touches `readers`.
pub(crate) async fn end_links_of_people(
    tx: &mut WorkspaceTx,
    readers: &Readers,
) -> Result<(), DbError> {
    let people: Option<Vec<Uuid>> = match readers {
        Readers::People(people) => Some(people.iter().map(|person| person.0).collect()),
        Readers::Everyone | Readers::Of(_) => None,
    };
    let keepers = sqlx::query_scalar(
        "SELECT DISTINCT kept_by FROM public_links
          WHERE workspace_id = $1 AND ($2::uuid[] IS NULL OR kept_by = ANY($2))",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(people)
    .fetch_all(tx.conn())
    .await?;
    end_lost(tx, keepers).await
}

/// The same after a change to who is on `list`, which touches the pages that have it, and those with a list that
/// adds to it.
pub(crate) async fn end_links_on(tx: &mut WorkspaceTx, list: AccessListId) -> Result<(), DbError> {
    let keepers = sqlx::query_scalar(
        "WITH RECURSIVE below AS (
           SELECT $2::uuid AS id
           UNION
           SELECT l.id FROM below JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = below.id
         ) SELECT DISTINCT l.kept_by FROM public_links l
             JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id
            WHERE l.workspace_id = $1 AND p.access_list_id IN (SELECT id FROM below)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(list.0)
    .fetch_all(tx.conn())
    .await?;
    end_lost(tx, keepers).await
}

/// The same after a move, which touches `page` and what is below it.
pub(crate) async fn end_links_below(tx: &mut WorkspaceTx, page: PageId) -> Result<(), DbError> {
    // Up from the pages with links, which are few, and not down through all that is below.
    let keepers = sqlx::query_scalar(
        "WITH RECURSIVE up AS (
           SELECT l.kept_by, l.page_id AS id FROM public_links l WHERE l.workspace_id = $1
           UNION
           SELECT up.kept_by, p.parent_id
             FROM up JOIN pages p ON p.workspace_id = $1 AND p.id = up.id
            WHERE p.parent_id IS NOT NULL AND up.id <> $2
         ) SELECT DISTINCT kept_by FROM up WHERE id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_all(tx.conn())
    .await?;
    end_lost(tx, keepers).await
}

/// Ends the links that `user` keeps in any workspace, because their account is disabled. Like the end of their
/// invites, this holds no lock of a workspace: an account can be disabled although one is busy. Call it when the
/// account is locked and its sessions are gone, so that nobody can make another link in its name.
pub(crate) async fn end_links_of(conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
    let ended: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "DELETE FROM public_links WHERE kept_by = $1 RETURNING workspace_id, page_id",
    )
    .bind(user.0)
    .fetch_all(&mut *conn)
    .await?;
    for (workspace, page) in ended {
        let entry = WorkspaceAudit::PublicLinkEnded {
            page: PageId(page),
            why: LinkEnd::KeeperDisabled,
        };
        record_apart(conn, WorkspaceId(workspace), &entry, None).await?;
    }
    Ok(())
}

impl crate::Db {
    /// Takes away the links whose end has come, a thousand at most, and returns how many it were. A link that has
    /// nobody to answer for it goes as well, should there ever be one.
    pub(crate) async fn end_expired_links(&self) -> Result<u64, DbError> {
        let ended = sqlx::query(
            "WITH over AS MATERIALIZED (
               SELECT l.workspace_id, l.id FROM public_links l
                WHERE l.ends_at <= now()
                   OR NOT EXISTS (SELECT 1 FROM memberships m
                                   WHERE m.workspace_id = l.workspace_id AND m.user_id = l.kept_by)
                LIMIT 1000 FOR UPDATE SKIP LOCKED
             ), ended AS (
               DELETE FROM public_links WHERE (workspace_id, id) IN (SELECT workspace_id, id FROM over)
               RETURNING workspace_id, page_id, ends_at
             ) INSERT INTO audit_log (workspace_id, id, action, subject_id, detail, via)
               SELECT workspace_id, uuidv7(), $1, page_id, CASE WHEN ends_at <= now() THEN $2 ELSE $3 END, $4
                 FROM ended",
        )
        .bind(zettel_api::AuditAction::PublicLinkEnded.as_str())
        .bind(LinkEnd::Expired.as_str())
        .bind(LinkEnd::KeeperLostAccess.as_str())
        .bind(crate::audit::VIA_SESSION)
        .execute(&self.pool)
        .await?;
        Ok(ended.rows_affected())
    }
}
