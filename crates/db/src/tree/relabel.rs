//! Pointing a subtree at another access list.

use uuid::Uuid;
use zettel_api::PageId;

use super::LivePage;
use crate::DbError;
use crate::access::PageList;
use crate::write::WorkspaceTx;

/// Makes `to` the list of `root`, and of every page below that had the list `root` had. It stops at
/// pages with a list of their own, and those that added to the old list add to the new one. Returns
/// the pages whose list changed, whether or not they are in the trash.
///
/// The caller has written the row of an own list before, and deletes one that is dropped after. When
/// the list that decides stays the same (an extending list that stands alone from now on, or adds to
/// another one) no page changes, but who can read them may.
///
/// # Errors
///
/// Fails if the query fails.
pub async fn relabel(
    tx: &mut WorkspaceTx,
    root: &mut LivePage,
    to: PageList,
) -> Result<Vec<PageId>, DbError> {
    let (old, new) = (root.list.effective(), to.effective());
    root.list = to;
    if old == new {
        return Ok(Vec::new());
    }
    let changed: Vec<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE sub AS (
           SELECT $2::uuid AS id, FALSE AS has_own_list
           UNION ALL
           SELECT c.id, l.id IS NOT NULL
             FROM sub s
             JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
             LEFT JOIN access_lists l ON l.workspace_id = $1 AND l.page_id = c.id
            WHERE NOT s.has_own_list
         ), relinked AS (
           UPDATE access_lists l SET inherits_from = $4 FROM sub
            WHERE sub.has_own_list AND l.workspace_id = $1 AND l.page_id = sub.id
              AND l.inherits_from = $3
         )
         UPDATE pages p SET access_list_id = $4 FROM sub
          WHERE NOT sub.has_own_list AND p.workspace_id = $1 AND p.id = sub.id
            AND p.access_list_id = $3
         RETURNING p.id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(root.page_id.0)
    .bind(old.0)
    .bind(new.0)
    .fetch_all(tx.conn())
    .await?;
    Ok(changed.into_iter().map(PageId).collect())
}

#[cfg(test)]
#[path = "relabel_tests.rs"]
mod tests;
