//! Invites to a page last only as long as the right of whoever made them.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, PageId, UserId, WorkspaceId};

use super::{as_person, readable_cte};
use crate::DbError;
use crate::write::WorkspaceTx;

/// Whether an invite to `page` that `creator` made is good now: their account is enabled, they have
/// full access to the page, and it is not in the trash.
///
/// To accept an invite, ask with the workspace's lock held, and with the rows of the creator's account
/// and membership locked, so that nobody takes the right away meanwhile.
///
/// # Errors
///
/// Fails if the query fails.
pub async fn can_be_accepted(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    creator: UserId,
    page: PageId,
) -> Result<bool, DbError> {
    let sql = concat!(
        readable_cte!(),
        "SELECT p.id FROM pages p
           JOIN readable r ON r.id = p.access_list_id
           JOIN users u ON u.id = $2 AND u.disabled_at IS NULL
          WHERE p.workspace_id = $1 AND p.id = $5 AND p.trashed_at IS NULL AND r.level = 40"
    );
    let good: Option<(Uuid,)> = as_person(sql, workspace, creator, AccessLevel::Full)
        .bind(page.0)
        .fetch_optional(conn)
        .await?;
    Ok(good.is_some())
}

/// Deletes the pending invites to pages whose creator no longer has full access to the page. Every
/// change that can take full access away ends with this.
///
/// It only tidies up: [`can_be_accepted`] is what refuses such an invite. So invites are kept that may
/// become good again, when the page leaves the trash or the account is enabled.
///
/// # Errors
///
/// Fails if a query fails.
pub(crate) async fn prune_page_invites(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    let workspace = tx.scope().workspace_id();
    let creators: Vec<Uuid> = sqlx::query_scalar(
        "SELECT DISTINCT created_by FROM invites
          WHERE workspace_id = $1 AND accepted_at IS NULL AND page_id IS NOT NULL
            AND created_by IS NOT NULL",
    )
    .bind(workspace.0)
    .fetch_all(tx.conn())
    .await?;
    for creator in creators.into_iter().map(UserId) {
        let sql = concat!(
            readable_cte!(),
            "DELETE FROM invites i
              WHERE i.workspace_id = $1 AND i.created_by = $2 AND i.accepted_at IS NULL
                AND i.page_id IS NOT NULL AND NOT EXISTS (
                  SELECT 1 FROM pages p JOIN readable r ON r.id = p.access_list_id
                   WHERE p.workspace_id = $1 AND p.id = i.page_id AND r.level = 40)
             RETURNING i.id"
        );
        let _deleted: Vec<(Uuid,)> = as_person(sql, workspace, creator, AccessLevel::Full)
            .fetch_all(tx.conn())
            .await?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "invite_rights_tests.rs"]
mod tests;
