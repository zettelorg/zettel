//! Having search read very many pages again without anybody waiting for it.
//!
//! What a page is found by is not all in its own row: a tag has a name, and may be on a hundred thousand pages. To give
//! each of them another version takes seconds, while everybody else who writes in the workspace waits. So whoever renames
//! a tag stores which pages they are, in the same transaction, and nothing else. The server then goes through them
//! ([`Db::read_again_step`]), and whatever a server leaves behind the next one finds.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{PageId, TagId, WorkspaceId};

use crate::once::Unnamed;
use crate::write::WorkspaceTx;
use crate::{Db, DbError, WorkspaceSignal};

/// How many pages are read again by one step, which is as long as others wait for it.
const PAGES: i64 = if cfg!(test) { 2 } else { 1_000 };

/// Every page that a tag is on, also those in the trash. Until that is done, whoever asked for it is told that search is
/// behind: see [`own`](super::own).
pub(crate) async fn read_again_of_tag(tx: &mut WorkspaceTx, tag: TagId) -> Result<(), DbError> {
    let pages: Vec<Vec<Uuid>> = sqlx::query_scalar(
        "INSERT INTO search_again (workspace_id, pages)
         SELECT $1, array_agg(page_id) FROM (
           SELECT page_id, (row_number() OVER (ORDER BY page_id) - 1) / $3 AS part
             FROM property_values WHERE workspace_id = $1 AND option_id = $2) of_tag
          GROUP BY part
         RETURNING pages",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(tag.0)
    .bind(PAGES)
    .fetch_all(tx.conn())
    .await?;
    let pages: Vec<PageId> = pages.into_iter().flatten().map(PageId).collect();
    if !pages.is_empty() {
        tx.signal(WorkspaceSignal::SearchedLater(pages));
    }
    Ok(())
}

/// One page, for a transaction that must not wait for whoever has its row. Whoever knows who asked for it says so with
/// [`WorkspaceSignal::SearchedLater`].
pub(crate) async fn read_again(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    page: PageId,
) -> Result<(), DbError> {
    sqlx::query("INSERT INTO search_again (workspace_id, pages) VALUES ($1, ARRAY[$2::uuid])")
        .bind(workspace.0)
        .bind(page.0)
        .execute(conn)
        .await?;
    Ok(())
}

impl Db {
    /// Waits until there is something to read again, since this was called the last time. It may miss something, so look
    /// from time to time as well.
    pub async fn read_again_due(&self) {
        self.read_again_due.notified().await;
    }

    /// Has search read the next pages again that wait for it. Says whether there were any.
    ///
    /// The versions and the end of the waiting are stored together, so a server that stops here has done all of it or
    /// nothing, and doing it twice does no harm.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn read_again_step(&self) -> Result<bool, DbError> {
        // What is of a deleted workspace goes with it.
        let next: Option<Uuid> = sqlx::query_scalar(
            "SELECT s.workspace_id FROM search_again s
               JOIN workspaces w ON w.id = s.workspace_id AND w.deleted_at IS NULL
              ORDER BY s.id LIMIT 1",
        )
        .fetch_optional(&self.pool)
        .await?;
        let Some(workspace) = next.map(WorkspaceId) else {
            return Ok(false);
        };
        let mut tx = match self.write_as_invitee(workspace, Unnamed::Machine).await {
            Ok(tx) => tx,
            // It was deleted just now.
            Err(DbError::Refused(_)) => return Ok(true),
            Err(error) => return Err(error),
        };
        let pages: Option<Vec<Uuid>> = sqlx::query_scalar(
            "DELETE FROM search_again WHERE workspace_id = $1 AND id =
               (SELECT id FROM search_again WHERE workspace_id = $1 ORDER BY id LIMIT 1)
             RETURNING pages",
        )
        .bind(workspace.0)
        .fetch_optional(tx.conn())
        .await?;
        if let Some(pages) = pages {
            sqlx::query(
                "UPDATE pages SET search_version = gen_random_uuid()
                  WHERE workspace_id = $1 AND id = ANY($2)",
            )
            .bind(workspace.0)
            .bind(&pages)
            .execute(tx.conn())
            .await?;
            let pages = pages.into_iter().map(PageId).collect();
            tx.signal(WorkspaceSignal::SearchedAnew(pages));
        }
        tx.commit().await?;
        Ok(true)
    }
}
