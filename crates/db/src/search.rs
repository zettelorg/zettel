//! What the search index is told about pages.

use uuid::Uuid;
use zettel_api::PageId;

use crate::DbError;
use crate::write::WorkspaceTx;

/// Has search read these pages again, after a change that is not in their own rows, such as a tag. Whatever
/// changes in a row of `pages` does so by itself: see the trigger `pages_new_search_version`.
///
/// # Errors
///
/// Fails if the query fails.
pub async fn touch_search(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<(), DbError> {
    let pages: Vec<Uuid> = pages.iter().map(|page| page.0).collect();
    sqlx::query(
        "UPDATE pages SET search_version = gen_random_uuid() WHERE workspace_id = $1 AND id = ANY($2)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .execute(tx.conn())
    .await?;
    Ok(())
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
