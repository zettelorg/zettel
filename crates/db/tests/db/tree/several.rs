//! Several pages that are moved, or taken out of the trash, together.

use anyhow::{Context as _, Result};
use zettel_api::{
    AccessChangeConsent, ApiErrorCode, ListEnd, MovePages, MovedPages, NewPlace, PageId, PagesMove,
    PagesRestore, PagesWere, ParentRef, Placement, PublicConsent, PublicReach, RestrictKeep,
    SeveralPages,
};
use zettel_db::{DbError, Named, Refusal, Scope};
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
        Err(DbError::RefusedNamed { refusal, named }) => Some((named, refusal)),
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
    let pages = moved.now.iter().flat_map(|place| &place.pages);
    pages.map(|page| page.id).collect()
}

/// Sends what an answer says about before to `move_pages`, as a program does that knows nothing but the answer.
async fn put_back(stage: &Stage, who: &Scope, was: &[PagesWere]) -> Result<()> {
    for were in was {
        let body: MovePages = serde_json::from_value(serde_json::to_value(were)?)?;
        stage.db.move_pages(who, &body.try_into()?).await?;
    }
    Ok(())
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

/// In the order in which they are named, wherever that is.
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
    stage.close().await
}

/// Whatever goes wherever: what the answer says about before is a request for each stretch of pages that stood together,
/// and with these the tree is what it was, in whichever order they are sent.
#[tokio::test]
async fn what_was_there_before_is_sent_back_as_it_is() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, top) = (&stage.db, &stage.owner, stage.pages.empty.top());
    let made = at_the_top(&stage, &["a", "b", "c", "d", "e"]).await?;
    let [a, b, c, d, _] = made[..] else {
        anyhow::bail!("not five pages");
    };
    let mut in_a = Vec::new();
    for title in ["w", "x", "y", "z"] {
        let place = NewPlace::last_in(below(a));
        in_a.push(stage.create(owner, place, title).await?.node.id);
    }
    let [w, x, y, z] = in_a[..] else {
        anyhow::bail!("not four pages");
    };
    let there = stage.pages.child;
    let from_two = into(&[z, d, b, x, c, w], below(there));
    let within = MovePages {
        position: Some(ListEnd::First),
        ..into(&[d, b], top)
    };
    // Each stretch, and what it stood after.
    for (to, stood) in [
        (
            from_two,
            vec![
                (vec![w, x], None),
                (vec![z], Some(y)),
                (vec![b, c, d], Some(a)),
            ],
        ),
        (within, vec![(vec![b], Some(a)), (vec![d], Some(c))]),
    ] {
        let to = PagesMove::try_from(to)?;
        for is_reversed in [false, true] {
            let mut was = db.move_pages(owner, &to).await?.was;
            let mut told: Vec<_> = was
                .iter()
                .map(|it| (it.page_ids.clone(), it.after_page_id))
                .collect();
            told.sort();
            let mut stood = stood.clone();
            stood.sort();
            assert_eq!(told, stood);
            if is_reversed {
                was.reverse();
            }
            put_back(&stage, owner, &was).await?;
            assert_eq!(stage.titles(top).await?, ["a", "b", "c", "d", "e"]);
            assert_eq!(stage.titles(below(a)).await?, ["w", "x", "y", "z"]);
        }
    }
    stage.close().await
}

/// Nobody is told of a page beside it that they cannot see, or that is in the trash, nor of what a page was in if they
/// cannot see that. Those two do not keep pages apart either.
#[tokio::test]
async fn what_was_there_is_told_as_far_as_its_reader_sees() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, owner, member) = (&stage.db, &stage.owner, &stage.member);
    let mut made = Vec::new();
    for title in ["seen", "one", "hidden", "trashed", "two", "last"] {
        let place = NewPlace::last_in(below(stage.pages.root));
        made.push(stage.create(owner, place, title).await?.node.id);
    }
    let [seen, one, hidden, trashed, two, _] = made[..] else {
        anyhow::bail!("not six pages");
    };
    db.restrict_page(owner, hidden, RestrictKeep::OnlyMe)
        .await?;
    db.trash_page(owner, trashed).await?;
    // The member may move that one, and cannot open its space.
    let full = "UPDATE access_grants SET level = 40 WHERE access_list_id = $1::uuid";
    let list = stage.pages.shared_list.0.to_string();
    assert_ne!(stage.test_db.run(full, &[&list]).await?, 0);

    let to = into(&[two, stage.pages.shared, one], stage.pages.team.top());
    let moved = db.move_pages(member, &PagesMove::try_from(to)?).await?;
    let [was] = moved.was.as_slice() else {
        anyhow::bail!("not one stretch: {:?}", moved.was);
    };
    assert_eq!(was.page_ids, [one, two]);
    assert_eq!(was.after_page_id, Some(seen));
    put_back(&stage, member, &moved.was).await?;
    let visible = stage.titles(below(stage.pages.root)).await?;
    let visible = visible.iter().map(String::as_str);
    let visible = visible.filter(|title| !["hidden", "trashed"].contains(title));
    let expected = ["Budget", "Notes for Gus", "seen", "one", "two", "last"];
    assert!(visible.eq(expected));

    // Out of the trash to where they were there is nothing to undo, and to another place there is.
    let both = SeveralPages::try_from(vec![one, two])?;
    for (to, count) in [
        (only(both.as_slice()), 0),
        (into(both.as_slice(), stage.pages.team.top()), 1),
    ] {
        db.trash_pages(member, &both).await?;
        let to = PagesRestore::try_from(to)?;
        let restored = db.restore_pages(member, &to).await?;
        assert_eq!(restored.was.len(), count);
        put_back(&stage, member, &restored.was).await?;
        let node = stage.read(member, two).await.context("it is gone")?.node;
        let parent_id = stage.pages.root;
        assert_eq!(node.placement, Placement::Child { parent_id });
    }
    stage.close().await
}

/// Nothing can be put into a page that is in the trash, so the answer names no such place.
#[tokio::test]
async fn a_page_that_is_still_in_the_trash_is_no_place_to_go_back_to() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    let top = stage.create(owner, NewPlace::last_in(pages.team.top()), "Top");
    let top = top.await?.node.id;
    // The first one is in the second one, and went there before it.
    for page in [pages.child, pages.root, top] {
        db.trash_page(owner, page).await?;
    }
    let back = PagesRestore::try_from(into(&[pages.child, top], pages.empty.top()))?;
    let restored = db.restore_pages(owner, &back).await?;
    assert_eq!(ids(&restored), [pages.child, top]);
    let [was] = restored.was.as_slice() else {
        anyhow::bail!("not only the one from the top: {:?}", restored.was);
    };
    assert_eq!(
        (was.page_ids.as_slice(), was.space_id),
        (&[top][..], Some(pages.team.id))
    );
    put_back(&stage, owner, &restored.was).await?;
    assert_eq!(stage.titles(pages.empty.top()).await?, ["Budget"]);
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
    let (which, why) = about(asked).context("nobody was asked")?;
    assert_eq!(which, Named::Pages(named.to_vec()));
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
        assert!(readers.change.gained.people.is_empty() && !readers.change.lost.people.is_empty());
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
        assert_eq!(refused, Some((Named::Unfit(vec![page]), refusal)));
    }
    // All of them at once, each with its reason: those that are not there together, whether or not somebody else can see
    // them.
    let named = [unknown, pages.child, pages.trashed, pages.orphaned];
    let to = PagesMove::try_from(into(&named, top))?;
    let refused = db.move_pages(member, &to).await;
    let refused = refused.err().context("they are moved")?;
    let (gone, hidden, trashed) = (unknown.0, pages.orphaned.0, pages.trashed.0);
    let words = format!(
        "pages {gone}, {hidden}: no such page; page {trashed}: this page is in the trash. Nothing was changed: send the \
         request again without them"
    );
    assert_eq!(refused.to_string(), words);
    assert_eq!(refused_as::<()>(Err(refused)), Some(ApiErrorCode::NotFound));
    let circle = into(&[pages.extended, pages.root], below(pages.child));
    let refused = db.move_pages(member, &PagesMove::try_from(circle)?).await;
    let (page, why) = about(refused).context("it is below itself")?;
    assert_eq!(page, Named::Pages(vec![pages.root]));
    assert_eq!(why.code, ApiErrorCode::Conflict);
    let order = stage.titles(below(pages.root)).await?;
    assert_eq!(order, ["Budget", "Notes for Gus"]);
    stage.close().await
}

/// With a hundred ids nobody could tell which one is not there.
#[tokio::test]
async fn a_refusal_about_the_place_says_so() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let (unknown, named) = (PageId::generate(), [pages.child]);
    let before = MovePages {
        before_page_id: Some(pages.trashed),
        ..only(&named)
    };
    let closed = pages.closed.top();
    for (to, field, refusal) in [
        (
            into(&named, below(unknown)),
            "parent_page_id",
            Refusal::NO_PAGE,
        ),
        (
            into(&named, below(pages.trashed)),
            "parent_page_id",
            Refusal::PAGE_TRASHED,
        ),
        (into(&named, closed), "space_id", Refusal::NO_SPACE),
    ] {
        let refused = about(db.move_pages(member, &PagesMove::try_from(to)?).await);
        assert_eq!(refused, Some((Named::Place { field }, refusal)));
    }
    for (to, field) in [
        (beside(&named, unknown), "after_page_id"),
        (before, "before_page_id"),
    ] {
        let refused = about(db.move_pages(member, &PagesMove::try_from(to)?).await);
        let place = refused.context("there is no such place")?.0;
        assert_eq!(place, Named::Place { field });
    }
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
    let expected = (Named::Pages(vec![hidden]), Refusal::WOULD_BE_PUBLIC);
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
    let expected = (Named::Pages(named.to_vec()), Refusal::NOT_IN_TRASH);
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
        assert_eq!(page, Named::Pages(vec![pages.child]));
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

/// `child` is in `middle`, which is in `root`, and each went to the trash by itself. Another place for `root` is none for
/// `child`, so the advice is to name the one between them.
#[tokio::test]
async fn a_page_between_two_of_them_has_to_be_named_too() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let place = NewPlace::last_in(below(pages.child));
    let child = stage.create(member, place, "Deep").await?.node.id;
    let (middle, root) = (pages.child, pages.root);
    for page in [child, middle, root] {
        db.trash_page(member, page).await?;
    }
    let two = [root, child];
    for request in [only(&two), into(&two, pages.team.top())] {
        let refused = db.restore_pages(member, &request.try_into()?).await;
        let (page, why) = about(refused).context("the one between is in the trash")?;
        assert_eq!(page, Named::Pages(vec![child]));
        assert_eq!(why.code, ApiErrorCode::ParentTrashed);
        assert!(why.message.contains("name that one too"), "{why:?}");
    }
    let all = into(&[root, child, middle], pages.team.top());
    let restored = db.restore_pages(member, &all.try_into()?).await?;
    assert_eq!(ids(&restored), [root, child, middle]);
    assert!(restored.went_along.is_empty());
    assert_eq!(stage.titles(below(middle)).await?, ["Salaries", "Deep"]);
    assert_eq!(
        stage.titles(below(root)).await?,
        ["Budget", "Notes for Gus"]
    );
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
