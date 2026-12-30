//! Putting a page somewhere else, with everything below it.
//!
//! [`relocate`] is the only code that changes what a page is in. Moving calls it, and so does restoring to
//! another place, so nobody gets around its rules by a trip through the trash.

use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, MovedPage, OldPlace, PageId,
    PageMove, Position, ReadersChange,
};

use super::announce::announce_relisted;
use super::order::position_in;
use super::read::read_page;
use super::relabel::{Goes, Relisted, relist};
use super::was::place_of;
use super::{Container, LivePage};
use crate::access::{PageList, WhoReads, list_in, prune_invites_below};
use crate::public::Publicity;
use crate::tenancy::note_old_place;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceSignal};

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

    /// For a move that the caller could only make with full access.
    pub(crate) const ACCESS_CHANGE_TAKES_FULL: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this changes who can see the page, which takes full access to it: choose a place that the same people can see",
    );

    /// The same for a program whose token never gives that, whatever its owner may do.
    pub(crate) const ACCESS_CHANGE_TAKES_SCOPE: Self = Self::new(
        ApiErrorCode::Forbidden,
        "this changes who can see the page, which takes a token with the scope `full`: choose a place that the same \
         people can see, or have the owner of the token move it",
    );

    /// For a page with more than [`MOST`] below it.
    pub(crate) const TOO_MANY_TO_MOVE: Self = Self::new(
        ApiErrorCode::TooManyPages,
        "this is more than 50,000 pages: move the pages below it first, one by one",
    );
}

/// How many pages may go to another space, or be read by others, by one move. Nobody else can write in the
/// workspace meanwhile, and gives up after five seconds. Tests do not make that many.
const MOST: i64 = if cfg!(test) { 7 } else { 50_000 };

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

/// What there is to say about a page that went to another place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Relocated {
    /// Who reads it now and who did before, if it takes its access from another place then.
    pub(super) readers: Option<ReadersChange>,
    /// Where it was, if the caller can put it back there. See [`place_of`].
    pub(super) was: Option<OldPlace>,
}

/// Puts `page` in another place, or in another order in the place where it is. It decides everything
/// first: the caller has read `page` as somebody who may edit it, and here they need `edit` on the
/// place as well. If the move changes who can read the page they need `full` on it, and to agree. So they do, with
/// another yes, if a public link shows the page there and did not `before`.
///
/// Every page below goes with it, also those that are in the trash or hidden from the caller.
pub(super) async fn relocate(
    tx: &mut WorkspaceTx,
    mut page: LivePage,
    to: &PageMove,
    before: Publicity,
) -> Result<Relocated, DbError> {
    let was = place_of(tx, &page).await?;
    let (place, order) = tx.place(to.place, AccessLevel::Edit).await?;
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
            let is_by_the_token = tx.scope().authority().ceiling() < AccessLevel::Full;
            return Err(if is_by_the_token {
                Refusal::ACCESS_CHANGE_TAKES_SCOPE.into()
            } else {
                Refusal::ACCESS_CHANGE_TAKES_FULL.into()
            });
        }
    }
    let goes = if page.space_id() == place.space_id() {
        Goes::Nowhere
    } else {
        Goes::ToAnotherSpace
    };
    if (effect, goes) != (AccessEffect::None, Goes::Nowhere) {
        refuse_too_many(tx, &page).await?;
    }
    let position = position_in(tx, &place, order, Some(&page)).await?;

    let readers = match effect {
        AccessEffect::None => None,
        AccessEffect::Changes { .. } => Some(WhoReads::now(tx, page.page_id()).await?),
    };
    store(tx, &mut page, &place, &position).await?;
    let mode = page.list().mode();
    let mut moved = relist(tx, &mut page, mode, goes).await?;
    if moved.iter().all(|other| other.id != page.page_id()) {
        // It keeps its list, and is somewhere else all the same.
        let list = page.list().effective();
        moved.push(Relisted {
            id: page.page_id(),
            before: list,
            after: list,
        });
    }
    announce_relisted(tx, moved);
    if let AccessEffect::Changes { from, to } = effect {
        // Also lists further down may have other readers now, though no page there has another list.
        // They are among the readers of these two: who is on such a list itself still is.
        let readers = Readers::Of(vec![from, to]);
        tx.signal(WorkspaceSignal::AccessChanged(readers));
        prune_invites_below(tx, page.page_id()).await?;
    }
    tx.agree_to_publish(page.page_id(), before, page.level())
        .await?;
    let readers = match readers {
        None => None,
        Some(readers) => {
            let now = WhoReads::now(tx, page.page_id()).await?;
            Some(readers.until(&now, tx).await?)
        }
    };
    Ok(Relocated { readers, was })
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

/// Refuses to take more pages along than can be done in the time that others are made to wait.
async fn refuse_too_many(tx: &mut WorkspaceTx, page: &LivePage) -> Result<(), DbError> {
    let is_too_many: bool = sqlx::query_scalar(
        "WITH RECURSIVE sub AS (
           SELECT $2::uuid AS id
           UNION ALL
           SELECT c.id FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
         ) SELECT count(*) > $3 FROM (SELECT 1 FROM sub LIMIT $3 + 1) AS counted",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(MOST)
    .fetch_one(tx.conn())
    .await?;
    if is_too_many {
        return Err(Refusal::TOO_MANY_TO_MOVE.into());
    }
    Ok(())
}

/// Stores the new place of `page` itself. [`relist()`] does the rest.
async fn store(
    tx: &mut WorkspaceTx,
    page: &mut LivePage,
    place: &Container,
    position: &Position,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    place.belongs_to(tx)?;
    sqlx::query(
        "UPDATE pages SET parent_id = $3, space_id = $4, position = $5
          WHERE workspace_id = $1 AND id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(place.space_id().0)
    .bind(position.as_str())
    .execute(tx.conn())
    .await?;
    page.parent_id = place.parent_id();
    page.space_id = place.space_id();
    Ok(())
}

impl Db {
    /// Moves a page with everything below it, or gives it another place in the order.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page` and `WorkspaceTx::place`, where the caller needs `edit`.
    /// `conflict` if the page would be below itself, and `bad_request` if it would be beside itself. If the move
    /// changes who can see the page, [`Refusal::ACCESS_CHANGE_TAKES_FULL`] or
    /// [`Refusal::ACCESS_CHANGE_TAKES_SCOPE`] without `full` on it, and `access_would_change` without their consent. If a public link shows it there,
    /// [`Refusal::PUBLIC_TAKES_FULL`] and [`Refusal::WOULD_BE_PUBLIC`] in the same way. Otherwise fails if a query
    /// fails.
    pub async fn move_page(
        &self,
        scope: &Scope,
        page: PageId,
        to: &PageMove,
    ) -> Result<MovedPage, DbError> {
        retry(|| self.move_page_once(scope, page, to)).await
    }

    async fn move_page_once(
        &self,
        scope: &Scope,
        page: PageId,
        to: &PageMove,
    ) -> Result<MovedPage, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Edit).await?;
        note_old_place(&mut tx, live.space_id(), live.parent_id()).await?;
        let shown = tx.publicity(page).await?;
        let Relocated { readers, was } = relocate(&mut tx, live, to, shown).await?;
        let moved = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(MovedPage::new(moved, readers, was))
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use zettel_api::{NewPlace, PageRestore, ParentRef, SpaceId};
    use zettel_test_support::fixtures::{PageWorld, Tree};

    use super::*;
    use crate::write::tests::{code, scope, world};

    /// `Plan` has three pages below it, and gets three more here, one of them in the trash.
    #[tokio::test]
    async fn a_page_with_too_many_below_goes_nowhere_else() -> Result<()> {
        let (test_db, world, db) = world().await?;
        let pages = PageWorld::create(&test_db, &world.a).await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let tree = Tree::new(&test_db, &world.a);
        let below = |page_id| ParentRef::Page { page_id };
        let mut last = pages.root;
        for _ in 0..3 {
            last = tree.page(below(pages.root), "More").await?;
        }
        tree.trash(last).await?;
        let to = |space_id: SpaceId, access_change| PageMove {
            place: NewPlace::first_in(ParentRef::Space { space_id }),
            access_change,
        };
        let there = to(pages.empty.id, AccessChangeConsent::Accept);
        db.move_page(&owner, pages.root, &there).await?;
        let back = to(pages.team.id, AccessChangeConsent::Accept);
        db.move_page(&owner, pages.root, &back).await?;

        tree.page(below(pages.root), "One too many").await?;
        let refused = db.move_page(&owner, pages.root, &there).await;
        let refused = refused.err().unwrap();
        assert_eq!(code(&refused), Some(ApiErrorCode::TooManyPages));
        assert!(refused.to_string().contains("one by one"), "{refused}");
        // Somebody who has not agreed is told what it would do, and can be told the other thing then.
        let ask = to(pages.empty.id, AccessChangeConsent::Ask);
        let asked = db.move_page(&owner, pages.root, &ask).await.err();
        let asked = asked.as_ref().and_then(code);
        assert_eq!(asked, Some(ApiErrorCode::AccessWouldChange));
        // Within the space it changes one page, however many there are.
        let within = to(pages.team.id, AccessChangeConsent::Ask);
        db.move_page(&owner, pages.root, &within).await?;

        // Nor by way of the trash, where it stays.
        db.trash_page(&owner, pages.root).await?;
        let parent = ParentRef::Space {
            space_id: pages.empty.id,
        };
        let access_change = AccessChangeConsent::Accept;
        let into = PageRestore::Into(PageMove {
            place: NewPlace::last_in(parent),
            access_change,
        });
        let refused = db.restore_page(&owner, pages.root, &into).await.err();
        let refused = refused.as_ref().and_then(code);
        assert_eq!(refused, Some(ApiErrorCode::TooManyPages));
        db.restore_page(&owner, pages.root, &PageRestore::Original)
            .await?;
        test_db.close().await
    }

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
