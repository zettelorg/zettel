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
///   page is stored in now.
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
    let shift = Shift {
        root: root.page_id,
        begins: Begins::AtThePage,
        old: stored.effective,
        new: after.effective(),
    };
    let changed = relink(tx, &[shift]).await?;
    if let (Some(dropped), SharingMode::Inherited) = (stored.own, to) {
        sqlx::query("DELETE FROM access_lists WHERE workspace_id = $1 AND id = $2")
            .bind(tx.scope().workspace_id().0)
            .bind(dropped.0)
            .execute(tx.conn())
            .await?;
    }
    root.list = after;
    Ok(changed.into_iter().map(|page| page.id).collect())
}

/// Whether the pages below one that moves have to follow it to another space.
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

/// Gives pages that were just stored in another place, all in the same one, what applies there: `above` is the list of
/// that place. Each keeps the kind of list that it has, and what is below it goes along as for [`relabel`]. None of
/// them is below another one.
///
/// If a page is in another space now, everything below it goes there as well, in the statement that gives those pages
/// their list: Postgres checks each page that is changed at the commit, and as often as it was changed. All of them are
/// returned then.
///
/// This and [`relabel`] are the only code that gives a page that is there another list or another space.
pub(super) async fn relist(
    tx: &mut WorkspaceTx,
    moved: impl IntoIterator<Item = (&mut LivePage, Goes)>,
    above: AccessListId,
) -> Result<Vec<Relisted>, DbError> {
    let (mut within, mut elsewhere) = (Vec::new(), Vec::new());
    for (page, goes) in moved {
        page.belongs_to(tx)?;
        let (begins, old, list) = match page.list {
            PageList::Inherited(old) => (Begins::AtThePage, old, PageList::Inherited(above)),
            PageList::Extended { own, parent } => {
                let list = PageList::Extended { own, parent: above };
                (Begins::AtItsOwnList, parent, list)
            }
            // It takes nothing from above.
            PageList::Restricted(own) => (Begins::AtThePage, own, PageList::Restricted(own)),
        };
        page.list = list;
        let shift = Shift {
            root: page.page_id,
            begins,
            old,
            new: list.above().unwrap_or(old),
        };
        match goes {
            Goes::Nowhere => within.push(shift),
            Goes::ToAnotherSpace => elsewhere.push((shift, page.space_id)),
        }
    }
    let mut changed = relink(tx, &within).await?;
    changed.extend(resettle(tx, &elsewhere).await?);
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

/// Whether a page itself is to use the new list, or only its own one is to add to that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Begins {
    AtThePage,
    AtItsOwnList,
}

/// `root` and what is below it take from the list `new` what they took from `old`.
#[derive(Debug, Clone, Copy)]
struct Shift {
    root: PageId,
    begins: Begins,
    old: AccessListId,
    new: AccessListId,
}

/// The page, the list that it had and the one that it has.
type RelistedRow = (Uuid, Uuid, Uuid);

fn relisted(rows: Vec<RelistedRow>) -> Vec<Relisted> {
    let relisted = rows.into_iter().map(|(page, before, after)| Relisted {
        id: PageId(page),
        before: AccessListId(before),
        after: AccessListId(after),
    });
    relisted.collect()
}

/// Does what these say, within the space of each. None of the roots is below another one.
///
/// The pages are found first, and looked up by their ids then. Only joined with them, every page of the workspace may be
/// read for the few that are below one: Postgres cannot tell how many a recursive query gives. `IS NOT DISTINCT FROM`
/// keeps it from the indexes on the lists, as in `PageInTrash::restore_all`: before the first `ANALYZE` after an import
/// it expects next to nothing in a list, and would read all of its pages again for each page.
async fn relink(tx: &mut WorkspaceTx, shifts: &[Shift]) -> Result<Vec<Relisted>, DbError> {
    let real: Vec<_> = shifts.iter().filter(|it| it.old != it.new).collect();
    if real.is_empty() {
        return Ok(Vec::new());
    }
    let is_own = |it: &&Shift| it.begins == Begins::AtItsOwnList;
    let changed: Vec<RelistedRow> = sqlx::query_as(
        "WITH RECURSIVE sub AS (
           SELECT root.id, root.has_own_list, root.old_list, root.new_list
             FROM unnest($2::uuid[], $3::boolean[], $4::uuid[], $5::uuid[]) AS root (id, has_own_list, old_list, new_list)
           UNION ALL
           SELECT c.id, l.id IS NOT NULL, s.old_list, s.new_list
             FROM sub s
             JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
             LEFT JOIN access_lists l ON l.workspace_id = $1 AND l.page_id = c.id
            WHERE NOT s.has_own_list
         ), relinked AS (
           UPDATE access_lists l SET inherits_from = sub.new_list FROM sub
            WHERE sub.has_own_list AND l.workspace_id = $1 AND l.page_id = sub.id
              AND l.page_id = ANY(ARRAY(SELECT id FROM sub WHERE has_own_list))
              AND l.inherits_from IS NOT DISTINCT FROM sub.old_list
         )
         UPDATE pages p SET access_list_id = sub.new_list FROM sub
          WHERE NOT sub.has_own_list AND p.workspace_id = $1 AND p.id = sub.id
            AND p.id = ANY(ARRAY(SELECT id FROM sub WHERE NOT has_own_list))
            AND p.access_list_id IS NOT DISTINCT FROM sub.old_list
         RETURNING p.id, sub.old_list, sub.new_list",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(real.iter().map(|it| it.root.0).collect::<Vec<_>>())
    .bind(real.iter().map(is_own).collect::<Vec<_>>())
    .bind(real.iter().map(|it| it.old.0).collect::<Vec<_>>())
    .bind(real.iter().map(|it| it.new.0).collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await?;
    Ok(relisted(changed))
}

/// Takes everything below each root along to the space, where the root is already, and does what [`relink`] does.
/// A page here has the list `old` only if it has it from the root, so there is no need to stop anywhere.
async fn resettle(
    tx: &mut WorkspaceTx,
    shifts: &[(Shift, SpaceId)],
) -> Result<Vec<Relisted>, DbError> {
    if shifts.is_empty() {
        return Ok(Vec::new());
    }
    let moved: Vec<RelistedRow> = sqlx::query_as(
        "WITH RECURSIVE sub AS (
           SELECT root.id, root.space_id, root.old_list, root.new_list
             FROM unnest($2::uuid[], $3::uuid[], $4::uuid[], $5::uuid[]) AS root (id, space_id, old_list, new_list)
           UNION ALL
           SELECT c.id, s.space_id, s.old_list, s.new_list
             FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
         ), lists AS (
           UPDATE access_lists l
              SET space_id = sub.space_id,
                  inherits_from = CASE WHEN l.inherits_from = sub.old_list THEN sub.new_list ELSE l.inherits_from END
             FROM sub WHERE l.workspace_id = $1 AND l.page_id = sub.id
         )
         UPDATE pages p
            SET space_id = sub.space_id,
                access_list_id = CASE WHEN p.access_list_id = sub.old_list THEN sub.new_list ELSE p.access_list_id END
           FROM sub WHERE p.workspace_id = $1 AND p.id = sub.id
         RETURNING p.id, old.access_list_id, new.access_list_id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(shifts.iter().map(|(it, _)| it.root.0).collect::<Vec<_>>())
    .bind(shifts.iter().map(|(_, space)| space.0).collect::<Vec<_>>())
    .bind(shifts.iter().map(|(it, _)| it.old.0).collect::<Vec<_>>())
    .bind(shifts.iter().map(|(it, _)| it.new.0).collect::<Vec<_>>())
    .fetch_all(tx.conn())
    .await?;
    Ok(relisted(moved))
}

#[cfg(test)]
#[path = "relabel_tests.rs"]
mod tests;
