//! Several pages that are moved, or taken out of the trash, together.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, ApiErrorCode, ListEnd, MovePages, MovedPages, NewPlace, OldPlace, PageId,
    PagesMove, PagesRestore, ParentRef, PublicConsent, PublicReach, SeveralPages, Side,
};
use zettel_db::{DbError, Named, Refusal};
use zettel_test_support::fixtures::{PublicLinks, Tree};

use super::support::{Stage, access_moved, announced, below, same_list};
use crate::support::refused_as;

const ACCEPT: AccessChangeConsent = AccessChangeConsent::Accept;

/// A request that names only pages.
fn only(page_ids: &[PageId]) -> MovePages {
    MovePages {
        page_ids: page_ids.to_vec(),
        parent_page_id: None,
        space_id: None,
        before_page_id: None,
        after_page_id: None,
        position: None,
        access_change: ACCEPT,
    }
}

fn into(page_ids: &[PageId], parent: ParentRef) -> MovePages {
    let (parent_page_id, space_id) = match parent {
        ParentRef::Page { page_id } => (Some(page_id), None),
        ParentRef::Space { space_id } => (None, Some(space_id)),
    };
    MovePages {
        parent_page_id,
        space_id,
        ..only(page_ids)
    }
}

fn beside(page_ids: &[PageId], after: PageId) -> MovePages {
    MovePages {
        after_page_id: Some(after),
        ..only(page_ids)
    }
}

/// Which page a refusal is about, and why.
fn about<T>(result: Result<T, DbError>) -> Option<(Named, Refusal)> {
    match result {
        Err(DbError::RefusedOne { refusal, named }) => Some((named, refusal)),
        Ok(_)
        | Err(
            DbError::Refused(_)
            | DbError::Constraint { .. }
            | DbError::Unavailable(_)
            | DbError::OutcomeUnknown(_)
            | DbError::Internal(_),
        ) => None,
    }
}

fn ids(moved: &MovedPages) -> Vec<PageId> {
    moved.pages.iter().map(|page| page.id()).collect()
}

/// These pages at the top of the owner's own space, in this order.
async fn at_the_top(stage: &Stage, titles: &[&str]) -> Result<Vec<PageId>> {
    let mut made = Vec::new();
    for title in titles {
        let last = NewPlace::last_in(stage.pages.empty.top());
        made.push(stage.create(&stage.owner, last, title).await?.node.id);
    }
    Ok(made)
}

/// In the order in which they are named, wherever that is, and with what they were told they go back.
#[tokio::test]
async fn they_stand_in_the_order_in_which_they_are_named() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, top) = (&stage.db, &stage.owner, stage.pages.empty.top());
    let made = at_the_top(&stage, &["a", "b", "c", "d", "e"]).await?;
    let [a, b, c, d, e] = made[..] else {
        anyhow::bail!("not five pages");
    };
    let first = MovePages {
        position: Some(ListEnd::First),
        ..into(&[d, b], top)
    };
    let before = MovePages {
        before_page_id: Some(e),
        ..only(&[c, a])
    };
    for (to, order) in [
        (into(&[c, a, c], top), ["b", "d", "e", "c", "a"]),
        (first, ["d", "b", "e", "c", "a"]),
        (beside(&[a, d], b), ["b", "a", "d", "e", "c"]),
        (before, ["b", "d", "c", "a", "e"]),
    ] {
        let to = PagesMove::try_from(to)?;
        let moved = db.move_pages(owner, &to).await?;
        assert_eq!(ids(&moved), to.pages().as_slice());
        assert!(moved.went_along.is_empty() && moved.readers.is_empty());
        assert_eq!(stage.titles(top).await?, order);
    }
    // Into another page and back: `d` stood after `b`, and `b` first.
    let moved = PagesMove::try_from(into(&[d, b], below(a)))?;
    let moved = db.move_pages(owner, &moved).await?;
    assert_eq!(stage.titles(below(a)).await?, ["d", "b"]);
    let after = NewPlace::NextTo {
        page_id: b,
        side: Side::After,
        within: Some(top),
    };
    let was: Vec<_> = moved.pages.iter().map(|page| page.was()).collect();
    let expected = [after, NewPlace::first_in(top)].map(|place| Some(OldPlace::from(place)));
    assert_eq!(was, expected);
    stage.close().await
}

/// A hundred of them in one gap, which leaves room for others.
#[tokio::test]
async fn as_many_as_one_request_names_fit_between_two() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, top) = (&stage.db, &stage.owner, stage.pages.empty.top());
    let ends = at_the_top(&stage, &["a", "z"]).await?;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let mut pages = Vec::new();
    for number in 0..SeveralPages::MAX {
        let page = tree.page(below(ends[1]), &format!("{number:03}")).await?;
        pages.push(page);
    }
    pages.reverse();
    let to = PagesMove::try_from(beside(&pages, ends[0]))?;
    db.move_pages(owner, &to).await?;
    let order = stage.titles(top).await?;
    let mut expected: Vec<_> = (0..SeveralPages::MAX)
        .map(|it| format!("{it:03}"))
        .collect();
    expected.reverse();
    assert_eq!(order[1..=SeveralPages::MAX], expected);
    assert_eq!((&*order[0], &*order[SeveralPages::MAX + 1]), ("a", "z"));
    stage.close().await
}

/// It goes along, and stays in what it is in. Everybody hears of it once.
#[tokio::test]
async fn one_below_another_one_stays_in_that() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let other = stage
        .create(member, NewPlace::last_in(pages.team.top()), "Other")
        .await?
        .node
        .id;
    let mut signals = db.signals();
    let named = [pages.restricted, other, pages.child];
    let to = PagesMove::try_from(into(&named, below(pages.extended)))?;
    // The restricted page goes with the one that it is in.
    let refused = db.move_pages(member, &to).await;
    let takes_full = Some(ApiErrorCode::Forbidden);
    assert_eq!(refused_as(refused), takes_full, "the guest would read them");
    let to = PagesMove::try_from(into(&named, pages.team.top()))?;
    let moved = db.move_pages(member, &to).await?;
    assert_eq!(ids(&moved), [other, pages.child]);
    assert_eq!(moved.went_along, [pages.restricted]);
    let team = same_list(pages.team.list, &[other, pages.child]);
    assert_eq!(announced(&mut signals)?, [team]);
    assert_eq!(stage.titles(below(pages.child)).await?, ["Salaries"]);
    let last_two = stage.titles(pages.team.top()).await?.split_off(3);
    assert_eq!(last_two, ["Other", "Budget"]);
    stage.close().await
}

/// Who has come and gone is said once for the pages where it is the same, and apart for one with a list of its own.
#[tokio::test]
async fn the_readers_are_said_once_for_each_list() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, owner, ..
    } = &stage;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let mut alike = Vec::new();
    for title in ["One", "Two"] {
        alike.push(tree.page(pages.team.top(), title).await?);
    }
    let named = [alike[0], pages.extended, alike[1]];
    let mut signals = db.signals();
    let to = into(&named, pages.empty.top());
    let ask = MovePages {
        access_change: AccessChangeConsent::Ask,
        ..to.clone()
    };
    let asked = db.move_pages(owner, &PagesMove::try_from(ask)?).await;
    let (first, why) = about(asked).context("nobody was asked")?;
    assert_eq!(first, Named::Page(alike[0]));
    assert_eq!(why.code, ApiErrorCode::AccessWouldChange);
    let moved = db.move_pages(owner, &PagesMove::try_from(to)?).await?;
    let readers: Vec<_> = moved
        .readers
        .iter()
        .map(|it| (it.page_ids.as_slice(), it.change.after))
        .collect();
    // The owner alone, and the owner with the guest.
    assert_eq!(readers, [(&alike[..], 1), (&[pages.extended][..], 2)]);
    for readers in &moved.readers {
        assert!(readers.change.gained.is_empty() && !readers.change.lost.is_empty());
    }
    let told = announced(&mut signals)?;
    let access = access_moved(pages.team.list, pages.empty.list);
    let count = told.iter().filter(|signal| **signal == access).count();
    assert_eq!(count, 1, "{told:?}");
    stage.close().await
}

/// The refusal says which page it is about, and nothing has moved.
#[tokio::test]
async fn all_of_them_go_or_none() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let unknown = PageId::generate();
    let top = pages.team.top();
    for (named, parent, page, refusal) in [
        ([pages.child, unknown], top, unknown, Refusal::NO_PAGE),
        // Nobody learns that it is there.
        (
            [pages.child, pages.orphaned],
            top,
            pages.orphaned,
            Refusal::NO_PAGE,
        ),
        (
            [pages.child, pages.trashed],
            top,
            pages.trashed,
            Refusal::PAGE_TRASHED,
        ),
    ] {
        let to = PagesMove::try_from(into(&named, parent))?;
        let refused = about(db.move_pages(member, &to).await);
        assert_eq!(refused, Some((Named::Page(page), refusal)));
    }
    let circle = into(&[pages.extended, pages.root], below(pages.child));
    let refused = db.move_pages(member, &PagesMove::try_from(circle)?).await;
    let (page, why) = about(refused).context("it is below itself")?;
    assert_eq!(page, Named::Page(pages.root));
    assert_eq!(why.code, ApiErrorCode::Conflict);
    let order = stage.titles(below(pages.root)).await?;
    assert_eq!(order, ["Budget", "Notes for Gus"]);
    stage.close().await
}

/// A person has to agree to each page that a public link would show.
#[tokio::test]
async fn no_page_becomes_public_among_others() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let a = &stage.world.a;
    let links = PublicLinks::new(&stage.test_db, a);
    let with_below = PublicReach::PageAndBelow;
    links.publish(pages.root, &a.owner, with_below).await?;
    let hidden = stage
        .create(owner, NewPlace::last_in(pages.team.top()), "Hidden")
        .await?
        .node
        .id;
    let to = PagesMove::try_from(into(&[pages.child, hidden], below(pages.root)))?;
    let refused = about(db.move_pages(owner, &to).await);
    let expected = (Named::Page(hidden), Refusal::WOULD_BE_PUBLIC);
    assert_eq!(refused, Some(expected));
    let yes = owner.clone().publishing(PublicConsent::Accept);
    db.move_pages(&yes, &to).await?;
    stage.close().await
}

/// What `trash_pages` has put there comes back with the same ids.
#[tokio::test]
async fn what_went_to_the_trash_together_comes_back_together() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let named = [pages.child, pages.diary, pages.root];
    let several = SeveralPages::try_from(named.to_vec())?;
    db.trash_pages(member, &several).await?;
    let back = PagesRestore::try_from(only(&named))?;
    let restored = db.restore_pages(member, &back).await?;
    assert_eq!(ids(&restored), [pages.diary, pages.root]);
    assert_eq!(restored.went_along, [pages.child]);
    let order = stage.titles(below(pages.root)).await?;
    assert_eq!(order, ["Budget", "Notes for Gus"]);
    let again = about(db.restore_pages(member, &back).await);
    let expected = (Named::Page(pages.child), Refusal::NOT_IN_TRASH);
    assert_eq!(again, Some(expected));
    stage.close().await
}

/// One that was put there before the page that it is in goes back into that, in whichever order the two are named.
#[tokio::test]
async fn a_page_goes_back_into_another_one_that_comes_back_with_it() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    for elsewhere in [false, true] {
        db.trash_page(member, pages.child).await?;
        db.trash_page(member, pages.root).await?;
        let alone = PagesRestore::try_from(only(&[pages.child]))?;
        let refused = about(db.restore_pages(member, &alone).await);
        let (page, why) = refused.context("what it was in is in the trash")?;
        assert_eq!(page, Named::Page(pages.child));
        assert_eq!(why.code, ApiErrorCode::ParentTrashed);
        let named = [pages.child, pages.root];
        let to = if elsewhere {
            into(&named, pages.team.top())
        } else {
            only(&named)
        };
        let to = PagesRestore::try_from(to)?;
        let restored = db.restore_pages(member, &to).await?;
        assert_eq!(ids(&restored), named);
        assert!(restored.went_along.is_empty());
        let order = stage.titles(below(pages.root)).await?;
        assert_eq!(order, ["Budget", "Notes for Gus"]);
        let top = stage.titles(pages.team.top()).await?;
        let expected = if elsewhere {
            ["Old plan", "Left behind", "Plan"]
        } else {
            ["Plan", "Old plan", "Left behind"]
        };
        assert_eq!(top, expected);
    }
    stage.close().await
}

/// Out of the trash to one place, in the order in which they are named.
#[tokio::test]
async fn they_come_back_to_another_place_in_their_order() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, member) = (&stage.db, &stage.pages, &stage.member);
    let named = [pages.child, pages.trashed];
    db.trash_page(member, pages.child).await?;
    let ask = MovePages {
        access_change: AccessChangeConsent::Ask,
        ..into(&named, below(pages.root))
    };
    let back = PagesRestore::try_from(ask)?;
    let restored = db.restore_pages(member, &back).await?;
    assert_eq!(ids(&restored), named);
    let order = stage.titles(below(pages.root)).await?;
    assert_eq!(order, ["Notes for Gus", "Budget", "Old plan"]);
    stage.close().await
}
