//! Putting a page somewhere else, with everything below it.
//!
//! [`relocate`] is the only code that changes what a page is in. Moving calls it, and so does restoring to
//! another place, so nobody gets around its rules by a trip through the trash.

use std::collections::HashSet;

use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, MovePage, Page, PageId, Position,
};

use super::announce::{announce_changed, with_lists};
use super::order::position_in;
use super::read::read_page;
use super::{Container, LivePage, relabel};
use crate::access::{PageList, list_in, prune_page_invites};
use crate::tenancy::note_old_place;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageSet, Readers, Refusal, Scope, WorkspaceSignal};

impl Refusal {
    /// For a page that would be somewhere below itself.
    pub(crate) const BELOW_ITSELF: Self = Self::new(
        ApiErrorCode::Conflict,
        "a page cannot go below itself or a page that is below it",
    );

    /// For a move that the caller may make, and has not said yes to.
    pub(crate) const ACCESS_WOULD_CHANGE: Self = Self::new(
        ApiErrorCode::AccessWouldChange,
        "this changes who can see the page",
    );
}

/// What going to another place does to who can read a page, and what is below it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AccessEffect {
    None,
    /// The page takes its access from `to`, and no more from `from`.
    Changes {
        from: AccessListId,
        to: AccessListId,
    },
}

/// `list` is the one of the page, and `destination` the one that applies where it goes. Whatever a page
/// takes from above, it takes from the new place then. A restricted page takes nothing.
fn access_effect(list: PageList, destination: AccessListId) -> AccessEffect {
    match list {
        PageList::Inherited(above) | PageList::Extended { parent: above, .. }
            if above != destination =>
        {
            AccessEffect::Changes {
                from: above,
                to: destination,
            }
        }
        PageList::Inherited(_) | PageList::Extended { .. } | PageList::Restricted(_) => {
            AccessEffect::None
        }
    }
}

/// Puts `page` in another place, or in another order in the place where it is. It decides everything
/// first: the caller has read `page` as somebody who may edit it, and here they need `edit` on the
/// place as well. If the move changes who can read the page they need `full` on it, and to agree.
///
/// Every page below goes with it, also those that are in the trash or hidden from the caller.
pub(super) async fn relocate(
    tx: &mut WorkspaceTx,
    mut page: LivePage,
    to: &MovePage,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let place = tx.container(to.parent, AccessLevel::Edit).await?;
    refuse_a_circle(tx, &page, &place).await?;
    let effect = access_effect(page.list(), list_in(tx, &place).await?);
    match (effect, page.level(), to.access_change) {
        (AccessEffect::None, _, _)
        | (AccessEffect::Changes { .. }, AccessLevel::Full, AccessChangeConsent::Accept) => {}
        (AccessEffect::Changes { .. }, AccessLevel::Full, AccessChangeConsent::Ask) => {
            return Err(Refusal::ACCESS_WOULD_CHANGE.into());
        }
        (
            AccessEffect::Changes { .. },
            AccessLevel::View | AccessLevel::Comment | AccessLevel::Edit,
            _,
        ) => {
            return Err(Refusal::LEVEL_TOO_LOW.into());
        }
    }
    let position = position_in(tx, &place, to.order, Some(&page)).await?;

    let before = page.list().effective();
    let moved = store(tx, &mut page, &place, &position).await?;
    let mode = page.list().mode();
    let relabelled: HashSet<PageId> = relabel(tx, &mut page, mode).await?.into_iter().collect();
    announce_moved(tx, moved, &relabelled, before, page.list().effective());
    if let AccessEffect::Changes { from, to } = effect {
        // Also lists further down may have other readers now, though no page there has another list.
        // They are among the readers of these two: who is on such a list itself still is.
        let readers = Readers::Of(vec![from, to]);
        tx.signal(WorkspaceSignal::AccessChanged(readers));
        prune_page_invites(tx).await?;
    }
    Ok(())
}

/// Refuses a place that is the page itself or below it, which would cut the pages off from their space.
async fn refuse_a_circle(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    place: &Container,
) -> Result<(), DbError> {
    let is_below: bool = sqlx::query_scalar(
        "WITH RECURSIVE up AS (
           SELECT q.id, q.parent_id FROM pages q WHERE q.workspace_id = $1 AND q.id = $3
           UNION ALL
           SELECT q.id, q.parent_id
             FROM up JOIN pages q ON q.workspace_id = $1 AND q.id = up.parent_id
         ) SELECT EXISTS (SELECT 1 FROM up WHERE id = $2)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .fetch_one(tx.conn())
    .await?;
    if is_below {
        return Err(Refusal::BELOW_ITSELF.into());
    }
    Ok(())
}

/// Stores the new place, and returns the pages to read again with the lists they have: `page`, or
/// everything that goes to another space. The lists are for [`relabel()`] to change.
async fn store(
    tx: &mut WorkspaceTx,
    page: &mut LivePage,
    place: &Container,
    position: &Position,
) -> Result<Vec<(PageId, AccessListId)>, DbError> {
    page.belongs_to(tx)?;
    place.belongs_to(tx)?;
    let workspace = tx.scope().workspace_id();
    sqlx::query(
        "UPDATE pages SET parent_id = $3, space_id = $4, position = $5
          WHERE workspace_id = $1 AND id = $2",
    )
    .bind(workspace.0)
    .bind(page.page_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(place.space_id().0)
    .bind(position.as_str())
    .execute(tx.conn())
    .await?;
    page.parent_id = place.parent_id();
    if page.space_id() == place.space_id() {
        return Ok(vec![(page.page_id(), page.list().effective())]);
    }
    page.space_id = place.space_id();
    let moved: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH RECURSIVE sub AS (
           SELECT $2::uuid AS id
           UNION ALL
           SELECT c.id FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
         ), lists AS (
           UPDATE access_lists l SET space_id = $3 FROM sub
            WHERE l.workspace_id = $1 AND l.page_id = sub.id
         )
         UPDATE pages p SET space_id = $3 FROM sub WHERE p.workspace_id = $1 AND p.id = sub.id
         RETURNING p.id, p.access_list_id",
    )
    .bind(workspace.0)
    .bind(page.page_id().0)
    .bind(place.space_id().0)
    .fetch_all(tx.conn())
    .await?;
    Ok(with_lists(moved).collect())
}

/// `relabelled` went from the list `before` to `after`. The rest of `moved` kept the list they have.
fn announce_moved(
    tx: &mut WorkspaceTx,
    moved: Vec<(PageId, AccessListId)>,
    relabelled: &HashSet<PageId>,
    before: AccessListId,
    after: AccessListId,
) {
    if !relabelled.is_empty() {
        tx.signal(WorkspaceSignal::Pages(PageSet::Changed {
            before,
            after,
            page_ids: relabelled.iter().copied().collect(),
        }));
    }
    let same = moved
        .into_iter()
        .filter(|(page, _)| !relabelled.contains(page));
    announce_changed(tx, same);
}

impl Db {
    /// Moves a page with everything below it, or gives it another place in the order.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page` and `WorkspaceTx::container`, where the caller needs `edit`.
    /// `conflict` if the page would be below itself, and `bad_request` if the order names no page
    /// there that they can see. If the move changes who can see the page, `forbidden` without `full`
    /// on it, and `access_would_change` without their consent. Otherwise fails if a query fails.
    pub async fn move_page(
        &self,
        scope: &Scope,
        page: PageId,
        to: &MovePage,
    ) -> Result<Page, DbError> {
        retry(|| self.move_page_once(scope, page, to)).await
    }

    async fn move_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        to: &MovePage,
    ) -> Result<Page, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        note_old_place(&mut tx, live.space_id(), live.parent_id()).await?;
        relocate(&mut tx, live, to).await?;
        let moved = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(moved)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_page_takes_from_above_decides_whether_a_move_changes_its_readers() {
        let [own, above, elsewhere] = [(); 3].map(|()| AccessListId::generate());
        let extended = PageList::Extended { own, parent: above };
        let changes = |to| AccessEffect::Changes { from: above, to };
        for (list, destination, effect) in [
            (PageList::Inherited(above), elsewhere, changes(elsewhere)),
            (extended, elsewhere, changes(elsewhere)),
            (PageList::Restricted(own), elsewhere, AccessEffect::None),
            (PageList::Inherited(above), above, AccessEffect::None),
            (extended, above, AccessEffect::None),
            (PageList::Restricted(own), above, AccessEffect::None),
            // It adds to the list above, and not to itself.
            (extended, own, changes(own)),
        ] {
            assert_eq!(access_effect(list, destination), effect, "{list:?}");
        }
    }
}
