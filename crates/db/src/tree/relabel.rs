//! Giving a page another access list, and with it the pages below.

use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SharingMode};

use super::LivePage;
use crate::DbError;
use crate::access::PageList;
use crate::write::WorkspaceTx;

/// Makes the list of `root` one of the kind `to`, and does everything that goes with it:
///
/// - It makes the page's own list if it needs one and has none, without anybody on it. A list that is
///   there stays, with whoever is on it. One that is not needed any more is deleted, with its grants.
/// - What an extending list adds to, and what a page without a list inherits, is the list of what the
///   page is stored in now. So a move first stores the new parent and space, and then calls this with
///   the kind the page has.
/// - Every page below that had the old list gets the new one. It stops at pages with a list of their
///   own, and those that added to the old list add to the new one.
///
/// Returns the pages whose list changed, whether or not they are in the trash. When the list that
/// decides stays the same (an extending list that stands alone from now on, or adds to another one) no
/// page changes, but who can read them may.
///
/// `root.list()` is right afterwards. Whoever is to be on a new list has to be added then.
///
/// # Errors
///
/// Fails if a query fails, or if `root` was read in another transaction.
pub async fn relabel(
    tx: &mut WorkspaceTx,
    root: &mut LivePage,
    to: SharingMode,
) -> Result<Vec<PageId>, DbError> {
    root.belongs_to(tx)?;
    let (before, kept) = (root.list, own_list(root.list));
    let above = list_above(tx, root.page_id).await?;
    let own = kept.unwrap_or_else(AccessListId::generate);
    let after = match to {
        SharingMode::Inherited => PageList::Inherited(above),
        SharingMode::Extended => PageList::Extended { own, parent: above },
        SharingMode::Restricted => PageList::Restricted(own),
    };
    store_own_list(tx, root.page_id, after).await?;
    let changed = if before.effective() == after.effective() {
        Vec::new()
    } else {
        relink(tx, root.page_id, before.effective(), after.effective()).await?
    };
    if let (Some(dropped), None) = (kept, own_list(after)) {
        sqlx::query("DELETE FROM access_lists WHERE workspace_id = $1 AND id = $2")
            .bind(tx.scope().workspace_id().0)
            .bind(dropped.0)
            .execute(tx.conn())
            .await?;
    }
    root.list = after;
    Ok(changed)
}

fn own_list(list: PageList) -> Option<AccessListId> {
    match list {
        PageList::Inherited(_) => None,
        PageList::Extended { own, .. } | PageList::Restricted(own) => Some(own),
    }
}

/// The list of the page above, or the default list of the space.
async fn list_above(tx: &mut WorkspaceTx, page: PageId) -> Result<AccessListId, DbError> {
    let list: Uuid = sqlx::query_scalar(
        "SELECT coalesce(above.access_list_id, dl.id)
           FROM pages p
           JOIN access_lists dl
             ON dl.workspace_id = $1 AND dl.space_id = p.space_id AND dl.page_id IS NULL
           LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
          WHERE p.workspace_id = $1 AND p.id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_one(tx.conn())
    .await?;
    Ok(AccessListId(list))
}

/// Writes the row of a list that belongs to `page`, if `list` is one.
async fn store_own_list(tx: &mut WorkspaceTx, page: PageId, list: PageList) -> Result<(), DbError> {
    let (own, parent) = match list {
        PageList::Inherited(_) => return Ok(()),
        PageList::Extended { own, parent } => (own, Some(parent.0)),
        PageList::Restricted(own) => (own, None),
    };
    sqlx::query(
        "INSERT INTO access_lists (workspace_id, id, space_id, page_id, inherits_from)
         SELECT $1, $3, p.space_id, p.id, $4 FROM pages p WHERE p.workspace_id = $1 AND p.id = $2
         ON CONFLICT (workspace_id, id) DO UPDATE SET inherits_from = EXCLUDED.inherits_from",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .bind(own.0)
    .bind(parent)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Points `root` and what goes with it from the list `old` to the list `new`.
async fn relink(
    tx: &mut WorkspaceTx,
    root: PageId,
    old: AccessListId,
    new: AccessListId,
) -> Result<Vec<PageId>, DbError> {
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
    .bind(root.0)
    .bind(old.0)
    .bind(new.0)
    .fetch_all(tx.conn())
    .await?;
    Ok(changed.into_iter().map(PageId).collect())
}

#[cfg(test)]
#[path = "relabel_tests.rs"]
mod tests;
