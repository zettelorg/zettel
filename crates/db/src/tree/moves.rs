//! Putting a page somewhere else, with everything below it.
//!
//! [`relocate_all`] is the only code that changes what a page is in. Moving calls it, and so does restoring to
//! another place, so nobody gets around its rules by a trip through the trash.

use std::collections::BTreeSet;

use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, MovedPage, NewPlace, Page,
    PageId, PageMove, ParentRef, Position, ReadersOfPages, Side,
};

use super::announce::announce_relisted;
use super::order::positions_in;
use super::read::read_page;
use super::relabel::{Goes, Relisted, relist};
use super::was::{StoodTogether, places_of};
use super::{Container, LivePage};
use crate::access::{PageList, ReadBefore, list_in, prune_invites_below};
use crate::codec::uuids;
use crate::one_of_several::all_or_none;
use crate::public::Publicities;
use crate::tenancy::note_old_place;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Named, Readers, Refusal, Scope, WorkspaceSignal};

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

    /// The same for several that have as many only together.
    pub(crate) const TOO_MANY_TO_MOVE_AT_ONCE: Self = Self::new(
        ApiErrorCode::TooManyPages,
        "with what is below them these are more than 50,000 pages: name fewer pages at a time",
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
    effect: AccessEffect,
    goes: Goes,
}

impl Going {
    /// Whether the pages below it have to follow it to another space, or to other readers.
    fn takes_others_along(&self) -> bool {
        (self.effect, self.goes) != (AccessEffect::None, Goes::Nowhere)
    }
}

/// What there is to say about pages that went to another place.
#[derive(Debug, Default)]
pub(super) struct Relocated {
    /// Who reads them now, and who did before, of those that take their access from another place then.
    pub(super) readers: Vec<ReadersOfPages>,
    /// Where they were, as far as the caller can see what that was in.
    pub(super) was: Vec<StoodTogether>,
}

/// Puts `pages` in another place, or in another order in the place where they are: one behind the other, in this
/// order. None of them is below another one. It decides everything
/// first: the caller has read each page as somebody who may edit it, and here they need `edit` on the
/// place as well. If the move changes who can read a page they need `full` on it, and to agree. So they do, with
/// another yes, if a public link shows a page there and did not `before`.
///
/// Every page below goes with them, also those that are in the trash or hidden from the caller.
///
/// Everybody else who writes in the workspace waits for this. So each question is one statement for all of the pages, and
/// how many statements there are does not depend on how many pages.
pub(super) async fn relocate_all(
    tx: &mut WorkspaceTx,
    pages: Vec<LivePage>,
    to: &PageMove,
    before: &Publicities,
) -> Result<Relocated, DbError> {
    for page in &pages {
        page.belongs_to(tx)?;
    }
    let ids: Vec<PageId> = pages.iter().map(LivePage::page_id).collect();
    let was = places_of(tx, &ids).await?;
    let is_about_the_place = |error: DbError| {
        let field = said_in(to.place);
        error.about(Named::Place { field })
    };
    let place = tx.place(to.place, AccessLevel::Edit).await;
    let (place, order) = place.map_err(is_about_the_place)?;
    refuse_a_circle(tx, &ids, &place).await?;
    let above = list_in(tx, &place).await?;
    let mut going = decided(tx.scope(), pages, (&place, above), to.access_change)?;
    refuse_too_many(tx, &going).await?;

    let moving: Vec<&LivePage> = going.iter().map(|one| &one.page).collect();
    let positions = positions_in(tx, &place, order, &moving).await;
    let positions = positions.map_err(is_about_the_place)?;
    let changes = |one: &&Going| one.effect != AccessEffect::None;
    let changing: Vec<_> = (going.iter().filter(changes))
        .map(|one| (one.page.page_id(), one.page.list()))
        .collect();
    let read_before = ReadBefore::note(tx, &changing).await?;
    store(tx, &mut going, &place, positions).await?;
    let moved = going.iter_mut().map(|one| (&mut one.page, one.goes));
    let mut moved = relist(tx, moved, above).await?;
    // The others keep their list, and are somewhere else all the same.
    let relisted: BTreeSet<PageId> = moved.iter().map(|page| page.id).collect();
    let others = going.iter().map(|one| &one.page);
    let others = others.filter(|page| !relisted.contains(&page.page_id()));
    moved.extend(others.map(|page| Relisted {
        id: page.page_id(),
        before: page.list().effective(),
        after: page.list().effective(),
    }));
    announce_relisted(tx, moved);
    announce_access(tx, &going);
    let changed: Vec<PageId> = changing.iter().map(|(page, _)| *page).collect();
    prune_invites_below(tx, &changed).await?;
    let each = going.iter().map(|one| &one.page);
    let each: Vec<_> = each.map(|page| (page.page_id(), page.level())).collect();
    tx.agree_to_publish_all(before, &each).await?;
    let readers = read_before.until_now(tx).await?;
    Ok(Relocated { readers, was })
}

/// Puts a page in another order in what it is in: nothing changes about who reads it. Says which page stood before it, of
/// those that the caller can see. The caller has read it as somebody who may edit it.
///
/// # Errors
///
/// As for `WorkspaceTx::place`, where the caller needs `edit`.
pub(crate) async fn reorder(
    tx: &mut WorkspaceTx,
    page: LivePage,
    place: NewPlace,
) -> Result<Option<PageId>, DbError> {
    let shown = tx.publicities(&[page.page_id()]).await?;
    let to = PageMove {
        place,
        access_change: AccessChangeConsent::Ask,
    };
    let relocated = relocate_all(tx, vec![page], &to, &shown).await;
    let Relocated { was, .. } = relocated.map_err(DbError::about_the_only_one)?;
    Ok(was.into_iter().next().and_then(|it| it.place.after))
}

/// The answer about a page that was moved or restored alone, as it is now.
pub(super) fn moved_alone(page: Page, Relocated { readers, was }: Relocated) -> MovedPage {
    let readers = readers.into_iter().next().map(|it| it.change);
    let was = was.into_iter().next().map(|it| it.place);
    MovedPage::new(page, readers, was)
}

/// The field of a request that says where the pages go.
fn said_in(place: NewPlace) -> &'static str {
    match place {
        NewPlace::In { parent, .. } => match parent {
            ParentRef::Page { .. } => "parent_page_id",
            ParentRef::Space { .. } => "space_id",
        },
        NewPlace::NextTo { side, .. } => match side {
            Side::Before => "before_page_id",
            Side::After => "after_page_id",
        },
    }
}

/// Tells the readers of each list that a page took its access from, once.
fn announce_access(tx: &mut WorkspaceTx, going: &[Going]) {
    let mut told = BTreeSet::new();
    for one in going {
        if let AccessEffect::Changes { from, to } = one.effect
            && told.insert(from)
        {
            // Also lists further down may have other readers now, though no page there has another list.
            // They are among the readers of these two: who is on such a list itself still is.
            let readers = Readers::Of(vec![from, to]);
            tx.signal(WorkspaceSignal::AccessChanged(readers));
        }
    }
}

/// What the move does to each of `pages`, if the caller may do that and agrees to it. `above` is the list of the place.
fn decided(
    scope: &Scope,
    pages: Vec<LivePage>,
    (place, above): (&Container, AccessListId),
    consent: AccessChangeConsent,
) -> Result<Vec<Going>, DbError> {
    let each = pages.into_iter().map(|page| (page.page_id(), page));
    all_or_none(each, Named::Pages, |page| {
        let effect = access_effect(page.list(), above);
        agrees(scope, &page, effect, consent)?;
        let goes = if page.space_id() == place.space_id() {
            Goes::Nowhere
        } else {
            Goes::ToAnotherSpace
        };
        Ok(Going { page, effect, goes })
    })
}

/// Refuses a place that is one of the pages itself or below it, which would cut the pages off from their space.
async fn refuse_a_circle(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    place: &Container,
) -> Result<(), DbError> {
    let above: Option<Uuid> = sqlx::query_scalar(
        "WITH RECURSIVE up AS (
           SELECT q.id, q.parent_id FROM pages q WHERE q.workspace_id = $1 AND q.id = $3
           UNION ALL
           SELECT q.id, q.parent_id
             FROM up JOIN pages q ON q.workspace_id = $1 AND q.id = up.parent_id
         ) SELECT id FROM up WHERE id = ANY($2) LIMIT 1",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(uuids(pages))
    .bind(place.parent_id().map(|parent| parent.0))
    .fetch_optional(tx.conn())
    .await?;
    match above {
        None => Ok(()),
        Some(page) => Err(Refusal::BELOW_ITSELF.about_page(PageId(page))),
    }
}

/// Refuses to take more pages along than can be done in the time that others are made to wait.
async fn refuse_too_many(tx: &mut WorkspaceTx, going: &[Going]) -> Result<(), DbError> {
    let tops = going.iter().filter(|one| one.takes_others_along());
    let tops: Vec<PageId> = tops.map(|one| one.page.page_id()).collect();
    let refusal = match tops.as_slice() {
        [] => return Ok(()),
        [page] => Refusal::TOO_MANY_TO_MOVE.about_page(*page),
        [..] => Refusal::TOO_MANY_TO_MOVE_AT_ONCE.into(),
    };
    let is_too_many: bool = sqlx::query_scalar(
        "WITH RECURSIVE sub AS (
           SELECT unnest($2::uuid[]) AS id
           UNION ALL
           SELECT c.id FROM sub s JOIN pages c ON c.workspace_id = $1 AND c.parent_id = s.id
         ) SELECT count(*) > $3 FROM (SELECT 1 FROM sub LIMIT $3 + 1) AS counted",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(uuids(&tops))
    .bind(MOST)
    .fetch_one(tx.conn())
    .await?;
    if is_too_many {
        return Err(refusal);
    }
    Ok(())
}

/// Stores the new place of the pages themselves, each with one of `positions`. [`relist()`] does the rest.
async fn store(
    tx: &mut WorkspaceTx,
    going: &mut [Going],
    place: &Container,
    positions: Vec<Position>,
) -> Result<(), DbError> {
    place.belongs_to(tx)?;
    let ids: Vec<PageId> = going.iter().map(|one| one.page.page_id()).collect();
    sqlx::query(
        "UPDATE pages p SET parent_id = $4, space_id = $5, position = new.position
           FROM unnest($2::uuid[], $3::text[]) AS new (id, position)
          WHERE p.workspace_id = $1 AND p.id = new.id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(uuids(&ids))
    .bind(positions.into_iter().map(String::from).collect::<Vec<_>>())
    .bind(place.parent_id().map(|parent| parent.0))
    .bind(place.space_id().0)
    .execute(tx.conn())
    .await?;
    for one in going {
        one.page.parent_id = place.parent_id();
        one.page.space_id = place.space_id();
    }
    Ok(())
}

impl Db {
    /// Moves a page with everything below it, or gives it another place in the order.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page` and `WorkspaceTx::place`, where the caller needs `edit`.
    /// `conflict` if the page would be below itself, and `bad_request` if it would be beside itself. If the move
    /// changes who can see the page, `Refusal::ACCESS_CHANGE_TAKES_FULL` or
    /// `Refusal::ACCESS_CHANGE_TAKES_SCOPE` without `full` on it, and `access_would_change` without their consent. If a public link shows it there,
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
        let shown = tx.publicities(&[page]).await?;
        let relocated = relocate_all(&mut tx, vec![live], to, &shown).await;
        let relocated = relocated.map_err(DbError::about_the_only_one)?;
        let moved = read_page(tx.conn(), scope, page).await?;
        tx.commit().await?;
        Ok(moved_alone(moved, relocated))
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use zettel_api::{MovePages, PageRestore, PagesMove, SpaceId};
    use zettel_test_support::fixtures::{PageWorld, Tree};

    use super::*;
    use crate::write::tests::{code, scope, world};

    /// Several pages that go to the top of a space, but for their ids.
    fn in_space(space_id: SpaceId) -> MovePages {
        MovePages {
            page_ids: Vec::new(),
            parent_page_id: None,
            space_id: Some(space_id),
            before_page_id: None,
            after_page_id: None,
            position: None,
            access_change: AccessChangeConsent::Ask,
        }
    }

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
        // Among others it is still that one, and two that are too many together go one after the other.
        let among = |page_ids| {
            PagesMove::try_from(MovePages {
                page_ids,
                access_change: AccessChangeConsent::Accept,
                ..in_space(pages.empty.id)
            })
        };
        let small = tree.page(pages.team.top(), "Small").await?;
        for (page_ids, words) in [
            (vec![pages.root], "one by one"),
            (vec![small, pages.root], "fewer pages at a time"),
        ] {
            let refused = db.move_pages(&owner, &among(page_ids)?).await;
            let refused = refused.err().unwrap();
            assert_eq!(code(&refused), Some(ApiErrorCode::TooManyPages));
            assert!(refused.to_string().contains(words), "{refused}");
        }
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
