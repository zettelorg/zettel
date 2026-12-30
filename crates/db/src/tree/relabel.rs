//! Giving a page another access list, and with it the pages below.

use uuid::Uuid;
use zettel_api::{AccessListId, PageId, SharingMode, SpaceId};

use super::LivePage;
use crate::DbError;
use crate::access::{PageList, stored_list};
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
pub(crate) async fn relabel(
    tx: &mut WorkspaceTx,
    root: &mut LivePage,
    to: SharingMode,
) -> Result<Vec<PageId>, DbError> {
    let changed = relist(tx, root, to, Goes::Nowhere).await?;
    Ok(changed.into_iter().map(|page| page.id).collect())
}

/// Whether the pages below `root` have to follow it to another space.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Goes {
    Nowhere,
    ToAnotherSpace,
}

/// A page to read again, with the list it had and the one it has now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Relisted {
    pub(super) id: PageId,
    pub(super) before: AccessListId,
    pub(super) after: AccessListId,
}

/// The same for a move, which has stored where `root` is now. If it is in another space, everything below
/// it goes there as well, in the statement that gives those pages their list: Postgres checks each page
/// that is changed at the commit, and as often as it was changed. All of them are returned then.
///
/// This is the only code that gives a page that is there another list or another space.
pub(super) async fn relist(
    tx: &mut WorkspaceTx,
    root: &mut LivePage,
    to: SharingMode,
    goes: Goes,
) -> Result<Vec<Relisted>, DbError> {
    root.belongs_to(tx)?;
    let stored = stored(tx, root.page_id).await?;
    let above = stored_list(tx, stored.space, stored.parent).await?;
    let own = stored.own.unwrap_or_else(AccessListId::generate);
    let after = match to {
        SharingMode::Inherited => PageList::Inherited(above),
        SharingMode::Extended => PageList::Extended { own, parent: above },
        SharingMode::Restricted => PageList::Restricted(own),
    };
    store_own_list(tx, root.page_id, after).await?;
    let (old, new) = (stored.effective, after.effective());
    let changed = match goes {
        Goes::ToAnotherSpace => resettle(tx, root.page_id, stored.space, old, new).await?,
        Goes::Nowhere if old == new => Vec::new(),
        Goes::Nowhere => relink(tx, root.page_id, old, new).await?,
    };
    if let (Some(dropped), SharingMode::Inherited) = (stored.own, to) {
        sqlx::query("DELETE FROM access_lists WHERE workspace_id = $1 AND id = $2")
            .bind(tx.scope().workspace_id().0)
            .bind(dropped.0)
            .execute(tx.conn())
            .await?;
    }
    root.list = after;
    Ok(changed)
}

/// Where a page is and which list it uses, as it is stored now. A [`LivePage`] may be older: a page
/// above it can have got another list since.
struct Stored {
    space: SpaceId,
    parent: Option<PageId>,
    effective: AccessListId,
    own: Option<AccessListId>,
}

async fn stored(tx: &mut WorkspaceTx, page: PageId) -> Result<Stored, DbError> {
    let (space, parent, effective, own): (Uuid, Option<Uuid>, Uuid, Option<Uuid>) = sqlx::query_as(
        "SELECT p.space_id, p.parent_id, p.access_list_id, own.id
           FROM pages p
           LEFT JOIN access_lists own ON own.workspace_id = $1 AND own.page_id = p.id
          WHERE p.workspace_id = $1 AND p.id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.0)
    .fetch_one(tx.conn())
    .await?;
    Ok(Stored {
        space: SpaceId(space),
        parent: parent.map(PageId),
        effective: AccessListId(effective),
        own: own.map(AccessListId),
    })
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
///
/// The pages are found first, and looked up by their ids then. Joined with them, every page of the workspace may be read
/// for the few that are below one: Postgres cannot tell how many a recursive query gives.
async fn relink(
    tx: &mut WorkspaceTx,
    root: PageId,
    old: AccessListId,
    new: AccessListId,
) -> Result<Vec<Relisted>, DbError> {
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
           UPDATE access_lists l SET inherits_from = $4
            WHERE l.workspace_id = $1 AND l.page_id = ANY(ARRAY(SELECT id FROM sub WHERE has_own_list))
              AND l.inherits_from = $3
         )
         UPDATE pages p SET access_list_id = $4
          WHERE p.workspace_id = $1 AND p.id = ANY(ARRAY(SELECT id FROM sub WHERE NOT has_own_list))
            AND p.access_list_id = $3
         RETURNING p.id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(root.0)
    .bind(old.0)
    .bind(new.0)
    .fetch_all(tx.conn())
    .await?;
    let relisted = changed.into_iter().map(|page| Relisted {
        id: PageId(page),
        before: old,
        after: new,
    });
    Ok(relisted.collect())
}

/// Takes everything below `root` along to `space`, where `root` is already, and does what [`relink`] does.
/// A page here has the list `old` only if it has it from `root`, so there is no need to stop anywhere.
async fn resettle(
    tx: &mut WorkspaceTx,
    root: PageId,
    space: SpaceId,
    old: AccessListId,
    new: AccessListId,
) -> Result<Vec<Relisted>, DbError> {
    let moved: Vec<(Uuid, Uuid, Uuid)> = sqlx::query_as(
        "WITH RECURSIVE sub AS (
           SELECT $2::uuid AS id
           UNION ALL
           SELECT c.id FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
         ), lists AS (
           UPDATE access_lists l
              SET space_id = $3,
                  inherits_from = CASE WHEN l.inherits_from = $4 THEN $5 ELSE l.inherits_from END
             FROM sub WHERE l.workspace_id = $1 AND l.page_id = sub.id
         )
         UPDATE pages p
            SET space_id = $3,
                access_list_id = CASE WHEN p.access_list_id = $4 THEN $5 ELSE p.access_list_id END
           FROM sub WHERE p.workspace_id = $1 AND p.id = sub.id
         RETURNING p.id, old.access_list_id, new.access_list_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(root.0)
    .bind(space.0)
    .bind(old.0)
    .bind(new.0)
    .fetch_all(tx.conn())
    .await?;
    let relisted = moved.into_iter().map(|(page, before, after)| Relisted {
        id: PageId(page),
        before: AccessListId(before),
        after: AccessListId(after),
    });
    Ok(relisted.collect())
}

#[cfg(test)]
#[path = "relabel_tests.rs"]
mod tests;
