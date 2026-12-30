//! Putting a page somewhere else, with everything below it.
//!
//! [`relocate_all`] is the only code that changes what a page is in. Moving calls it, and so does restoring to
//! another place, so nobody gets around its rules by a trip through the trash.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, MovedPage, PageId, PageMove,
    Position, ReadersChange, ReadersOfPages,
};

use super::announce::announce_relisted;
use super::order::{Order, position_in};
use super::read::read_page;
use super::relabel::{Goes, Relisted, relist};
use super::{Container, LivePage};
use crate::access::{PageList, ReadBefore, list_in, prune_invites_below};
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
        "this is more than 50,000 pages: move the pages below first, one by one",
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

/// Whether the caller may move `page` to where `effect` says, and has agreed to it.
fn agrees(
    scope: &Scope,
    page: &LivePage,
    effect: AccessEffect,
    consent: AccessChangeConsent,
) -> Result<(), Refusal> {
    match (effect, page.level(), consent) {
        (AccessEffect::None, _, _)
        | (AccessEffect::Changes { .. }, AccessLevel::Full, AccessChangeConsent::Accept) => Ok(()),
        (AccessEffect::Changes { .. }, AccessLevel::Full, AccessChangeConsent::Ask) => {
            Err(Refusal::ACCESS_WOULD_CHANGE)
        }
        (
            AccessEffect::Changes { .. },
            AccessLevel::View | AccessLevel::Comment | AccessLevel::Edit,
            _,
        ) => {
            let is_by_the_token = scope.authority().ceiling() < AccessLevel::Full;
            Err(if is_by_the_token {
                Refusal::ACCESS_CHANGE_TAKES_SCOPE
            } else {
                Refusal::ACCESS_CHANGE_TAKES_FULL
            })
        }
    }
}

/// A page of which everything is decided: it goes.
struct Going {
    page: LivePage,
    /// Whether a public link showed it.
    before: Publicity,
    effect: AccessEffect,
    goes: Goes,
}

impl Going {
    /// Whether the pages below it have to follow it to another space, or to other readers.
    fn takes_others_along(&self) -> bool {
        (self.effect, self.goes) != (AccessEffect::None, Goes::Nowhere)
    }
}

/// Puts `page` in another place: see [`relocate_all`], which does the same for several.
///
/// If the page takes its access from another place then, the answer says who reads it now and who did before.
pub(super) async fn relocate(
    tx: &mut WorkspaceTx,
    page: LivePage,
    to: &PageMove,
    before: Publicity,
) -> Result<Option<ReadersChange>, DbError> {
    let readers = relocate_all(tx, vec![(page, before)], to).await;
    let readers = readers.map_err(DbError::about_the_only_one)?;
    Ok(readers.into_iter().next().map(|it| it.change))
}

/// Puts `pages` in another place, or in another order in the place where they are: one behind the other, in this
/// order. None of them is below another one. It decides everything
/// first: the caller has read each page as somebody who may edit it, and here they need `edit` on the
/// place as well. If the move changes who can read a page they need `full` on it, and to agree. So they do, with
/// another yes, if a public link shows a page there and did not before: each page comes with whether one did.
///
/// Every page below goes with them, also those that are in the trash or hidden from the caller.
///
/// The answer says who reads those pages now, and who did before, that take their access from another place then.
pub(super) async fn relocate_all(
    tx: &mut WorkspaceTx,
    pages: Vec<(LivePage, Publicity)>,
    to: &PageMove,
) -> Result<Vec<ReadersOfPages>, DbError> {
    for (page, _) in &pages {
        page.belongs_to(tx)?;
    }
    let (place, mut order) = tx.place(to.place, AccessLevel::Edit).await?;
    refuse_a_circle(tx, &pages, &place).await?;
    let mut going = decided(tx, pages, &place, to.access_change).await?;
    refuse_too_many(tx, &going).await?;

    let (mut read_before, mut moved) = (ReadBefore::default(), Vec::new());
    for one in &mut going {
        let position = position_in(tx, &place, order, Some(&one.page)).await?;
        if let AccessEffect::Changes { .. } = one.effect {
            let (page, list) = (one.page.page_id(), one.page.list());
            read_before.note(tx, page, list).await?;
        }
        moved.extend(put(tx, one, &place, &position).await?);
        // The next one stands behind it.
        order = Order::After(one.page.page_id());
    }
    announce_relisted(tx, moved);
    let mut told = BTreeSet::new();
    for one in &going {
        if let AccessEffect::Changes { from, to } = one.effect
            && told.insert(from)
        {
            // Also lists further down may have other readers now, though no page there has another list.
            // They are among the readers of these two: who is on such a list itself still is.
            let readers = Readers::Of(vec![from, to]);
            tx.signal(WorkspaceSignal::AccessChanged(readers));
        }
    }
    for one in &going {
        let page = one.page.page_id();
        if let AccessEffect::Changes { .. } = one.effect {
            prune_invites_below(tx, page).await?;
        }
        let agreed = tx.agree_to_publish(page, one.before, one.page.level());
        agreed.await.map_err(|error| error.about_page(page))?;
    }
    read_before.until_now(tx).await
}

/// What the move does to each of `pages`, if the caller may do that and agrees to it.
async fn decided(
    tx: &mut WorkspaceTx,
    pages: Vec<(LivePage, Publicity)>,
    place: &Container,
    consent: AccessChangeConsent,
) -> Result<Vec<Going>, DbError> {
    let list = list_in(tx, place).await?;
    let decide = |(page, before): (LivePage, Publicity)| {
        let effect = access_effect(page.list(), list);
        agrees(tx.scope(), &page, effect, consent)
            .map_err(|refusal| DbError::from(refusal).about_page(page.page_id()))?;
        let goes = if page.space_id() == place.space_id() {
            Goes::Nowhere
        } else {
            Goes::ToAnotherSpace
        };
        Ok(Going {
            page,
            before,
            effect,
            goes,
        })
    };
    pages.into_iter().map(decide).collect()
}

/// Stores the place of one page, and what that does to the lists of it and of the pages below. Returns the pages to read
/// again.
async fn put(
    tx: &mut WorkspaceTx,
    one: &mut Going,
    place: &Container,
    position: &Position,
) -> Result<Vec<Relisted>, DbError> {
    let page = &mut one.page;
    store(tx, page, place, position).await?;
    let mode = page.list().mode();
    let mut moved = relist(tx, page, mode, one.goes).await?;
    if moved.iter().all(|other| other.id != page.page_id()) {
        // It keeps its list, and is somewhere else all the same.
        let list = page.list().effective();
        moved.push(Relisted {
            id: page.page_id(),
            before: list,
            after: list,
        });
    }
    Ok(moved)
}

/// Refuses a place that is one of the pages itself or below it, which would cut the pages off from their space.
async fn refuse_a_circle(
    tx: &mut WorkspaceTx,
    pages: &[(LivePage, Publicity)],
    place: &Container,
) -> Result<(), DbError> {
    let pages: Vec<Uuid> = pages.iter().map(|(page, _)| page.page_id().0).collect();
    let above: Option<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE up AS (
           SELECT q.id, q.parent_id FROM pages q WHERE q.workspace_id = $1 AND q.id = $3
           UNION ALL
           SELECT q.id, q.parent_id
             FROM up JOIN pages q ON q.workspace_id = $1 AND q.id = up.parent_id
         ) SELECT id FROM up WHERE id = ANY($2) LIMIT 1",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(pages)
    .bind(place.parent_id().map(|parent| parent.0))
    .fetch_optional(tx.conn())
    .await?;
    match above {
        None => Ok(()),
        Some(page) => Err(DbError::from(Refusal::BELOW_ITSELF).about_page(PageId(page))),
    }
}

/// Refuses to take more pages along than can be done in the time that others are made to wait.
async fn refuse_too_many(tx: &mut WorkspaceTx, going: &[Going]) -> Result<(), DbError> {
    let tops = going.iter().filter(|one| one.takes_others_along());
    let tops: Vec<Uuid> = tops.map(|one| one.page.page_id().0).collect();
    if tops.is_empty() {
        return Ok(());
    }
    let is_too_many: bool = sqlx::query_scalar(
        "WITH RECURSIVE sub AS (
           SELECT unnest($2::uuid[]) AS id
           UNION ALL
           SELECT c.id FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
         ) SELECT count(*) > $3 FROM (SELECT 1 FROM sub LIMIT $3 + 1) AS counted",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(tops)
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
        let readers = relocate(&mut tx, live, to, shown).await?;
        let moved = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(MovedPage::new(moved, readers))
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
