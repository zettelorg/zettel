//! Moving pages: who may, what goes along, and who is told.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use uuid::Uuid;
use zettel_api::{
    AccessChangeConsent, AccessLevel, AccessListId, ApiErrorCode, ChangedPeople, GivenLevel,
    Grantee, NewPlace, PageId, PageMove, PageRestore, ParentRef, Placement,
};
use zettel_test_support::fixtures::Tree;

use super::support::{
    EDIT, FULL, Stage, VIEW, access_moved, announced, below, changed, refusal, same_list,
};
use crate::support::refused_as;

const ASK: AccessChangeConsent = AccessChangeConsent::Ask;
const ACCEPT: AccessChangeConsent = AccessChangeConsent::Accept;

fn last_in(parent: ParentRef, access_change: AccessChangeConsent) -> PageMove {
    PageMove {
        place: NewPlace::last_in(parent),
        access_change,
    }
}

/// Where a page is: its space, its parent and its list.
async fn place(stage: &Stage, page: PageId) -> Result<(Uuid, Option<Uuid>, Uuid)> {
    let place =
        sqlx::query_as("SELECT space_id, parent_id, access_list_id FROM pages WHERE id = $1");
    Ok(place.bind(page.0).fetch_one(stage.test_db.pool()).await?)
}

#[tokio::test]
async fn whoever_may_edit_two_places_moves_pages_between_them() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, member, ..
    } = &stage;
    let mut signals = db.signals();
    let to = last_in(pages.team.top(), ASK);
    let moved = db.move_page(member, pages.child, &to).await?;
    assert_eq!(moved.node.placement, Placement::Root);
    let team = pages.team.list;
    assert_eq!(announced(&mut signals)?, [same_list(team, &[pages.child])]);
    let order = ["Plan", "Old plan", "Left behind", "Budget"];
    assert_eq!(stage.titles(pages.team.top()).await?, order);
    // What was below it still is.
    let below_child = Placement::Child {
        parent_id: pages.child,
    };
    let restricted = stage.read(member, pages.restricted).await;
    assert_eq!(
        restricted.map(|page| page.node.placement),
        Some(below_child)
    );

    for (place, titles) in [
        (
            NewPlace::first_in(pages.team.top()),
            ["Budget", "Plan", "Old plan", "Left behind"],
        ),
        (
            NewPlace::after(pages.root),
            ["Plan", "Budget", "Old plan", "Left behind"],
        ),
        (
            NewPlace::before(pages.root),
            ["Budget", "Plan", "Old plan", "Left behind"],
        ),
        // It is right there already.
        (
            NewPlace::before(pages.root),
            ["Budget", "Plan", "Old plan", "Left behind"],
        ),
    ] {
        let to = PageMove { place, ..to };
        db.move_page(member, pages.child, &to).await?;
        assert_eq!(stage.titles(pages.team.top()).await?, titles, "{place:?}");
    }
    let to = PageMove {
        place: NewPlace::after(pages.child),
        ..to
    };
    let moved = db.move_page(member, pages.child, &to).await;
    assert_eq!(refused_as(moved), Some(ApiErrorCode::BadRequest));
    stage.close().await
}

/// In a full place, the page that moves has a position there already, which one of the others gets.
#[tokio::test]
async fn a_page_moves_within_a_place_that_needs_new_positions() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, owner, ..
    } = &stage;
    let top = pages.empty.top();
    let mut made = Vec::new();
    for title in ["a", "b", "c", "d"] {
        made.push(
            stage
                .create(owner, NewPlace::last_in(top), title)
                .await?
                .node
                .id,
        );
    }
    // `d` has the position that `c` will get, and between `b` and `c` there is no room left.
    for (page, position) in [
        (made[0], "Zz".to_owned()),
        (made[1], format!("Zz{}1", "0".repeat(61))),
        (made[2], format!("Zz{}2", "0".repeat(61))),
        (made[3], "a3".to_owned()),
    ] {
        sqlx::query("UPDATE pages SET position = $2 WHERE id = $1")
            .bind(page.0)
            .bind(position)
            .execute(stage.test_db.pool())
            .await?;
    }
    let to = PageMove {
        place: NewPlace::after(made[1]),
        access_change: ASK,
    };
    db.move_page(owner, made[3], &to).await?;
    assert_eq!(stage.titles(top).await?, ["a", "b", "d", "c"]);
    let positions: Vec<String> =
        sqlx::query_scalar("SELECT position FROM pages WHERE space_id = $1 ORDER BY position")
            .bind(pages.empty.id.0)
            .fetch_all(stage.test_db.pool())
            .await?;
    assert_eq!(positions, ["a0", "a1", "a2", "a3"]);
    stage.close().await
}

/// The new positions are for the place where the page goes. Where it still is, another page may have the
/// one it gets.
#[tokio::test]
async fn a_page_comes_from_elsewhere_to_a_place_that_needs_new_positions() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, owner) = (&stage.pages, &stage.owner);
    let from = pages.empty.top();
    let mut made = Vec::new();
    for title in ["a", "b", "c"] {
        made.push(
            stage
                .create(owner, NewPlace::last_in(from), title)
                .await?
                .node
                .id,
        );
    }
    let to = below(made[0]);
    let first = stage
        .create(owner, NewPlace::last_in(to), "x")
        .await?
        .node
        .id;
    let long = "UPDATE pages SET position = 'Zz' || repeat('0', 61) || '1' WHERE id = $1";
    let long = sqlx::query(long).bind(first.0);
    long.execute(stage.test_db.pool()).await?;
    stage.create(owner, NewPlace::last_in(to), "y").await?;
    // `x` and `y` get `a0` and `a2`, and `c` the one between. That is what `b` has.
    let between = "UPDATE pages SET position = 'Zz' || repeat('0', 61) || '2' WHERE title = 'y'";
    sqlx::query(between).execute(stage.test_db.pool()).await?;
    let to = PageMove {
        place: NewPlace::after(first),
        access_change: ASK,
    };
    stage.db.move_page(owner, made[2], &to).await?;
    assert_eq!(stage.titles(below(made[0])).await?, ["x", "c", "y"]);
    assert_eq!(stage.titles(from).await?, ["a", "b"]);
    stage.close().await
}

#[tokio::test]
async fn a_page_never_goes_below_itself() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let grandchild = stage.create(&stage.owner, NewPlace::last_in(below(pages.child)), "x");
    let grandchild = grandchild.await?.node.id;
    for parent in [pages.root, pages.child, grandchild] {
        let to = last_in(below(parent), ACCEPT);
        let moved = stage.db.move_page(&stage.owner, pages.root, &to).await;
        assert_eq!(
            refused_as(moved),
            Some(ApiErrorCode::Conflict),
            "{parent:?}"
        );
    }
    stage.close().await
}

/// Alone, each of the two is fine.
#[tokio::test]
async fn of_two_moves_that_cross_one_is_refused() -> Result<()> {
    let stage = Stage::new().await?;
    let (top, owner) = (stage.pages.empty.top(), &stage.owner);
    let a = stage
        .create(owner, NewPlace::last_in(top), "a")
        .await?
        .node
        .id;
    let b = stage
        .create(owner, NewPlace::last_in(top), "b")
        .await?
        .node
        .id;
    let mut movers = JoinSet::new();
    for (page, to) in [(a, b), (b, a)] {
        let (db, owner) = (stage.db.clone(), owner.clone());
        movers.spawn(async move { db.move_page(&owner, page, &last_in(below(to), ASK)).await });
    }
    let mut refused: Vec<_> = movers
        .join_all()
        .await
        .into_iter()
        .map(refused_as)
        .collect();
    refused.sort_by_key(Option::is_some);
    assert_eq!(refused, [None, Some(ApiErrorCode::Conflict)]);
    stage.close().await
}

#[tokio::test]
async fn both_ends_of_a_move_have_to_be_the_callers_to_change() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let team = pages.team.top();
    for (who, page, to, code) in [
        (
            &stage.guest,
            pages.extended,
            below(pages.extended),
            ApiErrorCode::Forbidden,
        ),
        (
            &stage.guest,
            pages.root,
            below(pages.extended),
            ApiErrorCode::NotFound,
        ),
        (
            &stage.member,
            pages.trashed,
            team,
            ApiErrorCode::PageTrashed,
        ),
        (
            &stage.member,
            pages.child,
            below(pages.trashed),
            ApiErrorCode::PageTrashed,
        ),
        (
            &stage.member,
            pages.child,
            pages.closed.top(),
            ApiErrorCode::NotFound,
        ),
        (
            &stage.owner,
            pages.child,
            below(pages.restricted),
            ApiErrorCode::NotFound,
        ),
        (
            &stage.owner,
            pages.child,
            below(PageId::generate()),
            ApiErrorCode::NotFound,
        ),
    ] {
        let moved = stage.db.move_page(who, page, &last_in(to, ACCEPT)).await;
        assert_eq!(refused_as(moved), Some(code), "{page:?} to {to:?}");
    }
    let before = place(&stage, pages.child).await?;
    assert_eq!(before.1, Some(pages.root.0));
    stage.close().await
}

/// To read a place, or to comment there, is not enough, also when nobody's access would change.
#[tokio::test]
async fn a_page_goes_nowhere_where_the_caller_may_only_read() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let library = tree.team_space("Library").await?;
    let comment = AccessLevel::Comment;
    tree.grant(library.list, Grantee::Everyone, comment).await?;
    let book = tree.page(library.top(), "Book").await?;
    for (page, to) in [
        (pages.restricted, library.top()),
        (pages.restricted, below(book)),
        (book, library.top()),
        (book, pages.private.top()),
    ] {
        for consent in [ASK, ACCEPT] {
            let moved = stage
                .db
                .move_page(&stage.member, page, &last_in(to, consent))
                .await;
            assert_eq!(
                refused_as(moved),
                Some(ApiErrorCode::Forbidden),
                "{page:?} to {to:?}"
            );
        }
    }
    stage.close().await
}

/// For a page without a list of its own, one that adds to the list above, and one that stands alone.
#[tokio::test]
async fn a_move_that_changes_who_can_read_takes_full_access_and_consent() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db,
        pages,
        member,
        owner,
        ..
    } = &stage;
    let private = pages.private.top();
    for page in [pages.child, pages.extended] {
        // They may only edit it, however full their access is where it would go.
        let before = place(&stage, page).await?;
        for consent in [ASK, ACCEPT] {
            let moved = db.move_page(member, page, &last_in(private, consent)).await;
            assert_eq!(refused_as(moved), Some(ApiErrorCode::Forbidden));
        }
        let to = pages.empty.top();
        let asked = db.move_page(owner, page, &last_in(to, ASK)).await;
        assert_eq!(refused_as(asked), Some(ApiErrorCode::AccessWouldChange));
        assert_eq!(place(&stage, page).await?, before, "nothing has moved");
        let moved = db.move_page(owner, page, &last_in(to, ACCEPT)).await?;
        assert_eq!(moved.node.space_id, Some(pages.empty.id));
        assert_eq!(stage.read(member, page).await, None);
    }
    // The guest was added to this one, and still is.
    assert!(stage.read(&stage.guest, pages.extended).await.is_some());
    assert_eq!(
        place(&stage, pages.extended).await?.2,
        pages.extended_list.0
    );

    // Its list stands alone, so nobody has to be asked. An editor is enough.
    let lower = "UPDATE access_grants SET level = 30 WHERE access_list_id = $1";
    sqlx::query(lower)
        .bind(pages.restricted_list.0)
        .execute(stage.test_db.pool())
        .await?;
    let to = last_in(private, ASK);
    let moved = db.move_page(member, pages.restricted, &to).await?;
    assert_eq!(moved.node.level, EDIT);
    let (space, parent, list) = place(&stage, pages.restricted).await?;
    let expected = (pages.private.id.0, None, pages.restricted_list.0);
    assert_eq!((space, parent, list), expected);
    stage.close().await
}

/// Nobody finds out from a refusal that there is a page they cannot see.
#[tokio::test]
async fn what_is_hidden_is_refused_like_what_does_not_exist() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let unknown = PageId::generate();
    let to = last_in(pages.team.top(), ACCEPT);
    let mut answers = Vec::new();
    for page in [unknown, pages.restricted, pages.shared] {
        answers.push(refusal(stage.db.move_page(&stage.owner, page, &to).await));
        let into = last_in(below(page), ACCEPT);
        let moved = stage.db.move_page(&stage.owner, pages.child, &into);
        answers.push(refusal(moved.await));
    }
    assert!(answers[0].is_some());
    answers.dedup();
    assert_eq!(answers.len(), 1, "{answers:?}");
    let mut orders = Vec::new();
    for page_id in [unknown, pages.orphaned, pages.child] {
        let to = PageMove {
            place: NewPlace::before(page_id),
            ..to
        };
        orders.push(refusal(
            stage.db.move_page(&stage.owner, pages.child, &to).await,
        ));
    }
    orders.dedup();
    assert_eq!(orders.len(), 1, "{orders:?}");
    stage.close().await
}

/// The lists that belong to pages of a space are in that space, or Postgres refuses the commit. Here is
/// what else has to be right: nothing stays behind, whoever may see it.
#[tokio::test]
async fn everything_below_goes_to_the_other_space() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, owner, ..
    } = &stage;
    let old = stage.create(owner, NewPlace::last_in(below(pages.child)), "old");
    let old = old.await?.node.id;
    db.trash_page(owner, old).await?;
    let mut signals = db.signals();
    let to = last_in(pages.empty.top(), ACCEPT);
    db.move_page(owner, pages.root, &to).await?;
    let (team, empty) = (pages.team.list, pages.empty.list);
    let expected = [
        changed(team, empty, &[pages.root, pages.child, old]),
        access_moved(team, empty),
        same_list(pages.restricted_list, &[pages.restricted]),
        same_list(pages.extended_list, &[pages.extended]),
    ];
    let told = announced(&mut signals)?;
    assert_eq!(told.len(), expected.len(), "{told:?}");
    for signal in expected {
        assert!(told.contains(&signal), "{signal:?}: {told:?}");
    }
    for (page, parent, list) in [
        (pages.root, None, empty),
        (pages.child, Some(pages.root), empty),
        (old, Some(pages.child), empty),
        (pages.restricted, Some(pages.child), pages.restricted_list),
        (pages.extended, Some(pages.root), pages.extended_list),
    ] {
        let expected = (pages.empty.id.0, parent.map(|parent| parent.0), list.0);
        assert_eq!(place(&stage, page).await?, expected);
    }
    let above: Option<Uuid> =
        sqlx::query_scalar("SELECT inherits_from FROM access_lists WHERE id = $1")
            .bind(pages.extended_list.0)
            .fetch_one(stage.test_db.pool())
            .await?;
    assert_eq!(above.map(AccessListId), Some(empty));
    stage.close().await
}

/// The page keeps its list, but that adds to another one now. Without a word about access, nobody would
/// load again what they can read.
#[tokio::test]
async fn a_page_that_adds_people_tells_that_access_changed() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let mut signals = stage.db.signals();
    let to = last_in(pages.empty.top(), ACCEPT);
    let moved = stage.db.move_page(&stage.owner, pages.extended, &to);
    moved.await?;
    let told = [
        same_list(pages.extended_list, &[pages.extended]),
        access_moved(pages.team.list, pages.empty.list),
    ];
    assert_eq!(announced(&mut signals)?, told);
    stage.close().await
}

/// The guest invite rests on the full access of whoever made it.
#[tokio::test]
async fn an_invite_goes_with_the_full_access_of_its_creator() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, owner) = (&stage.pages, &stage.world.a.owner);
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let admin = Grantee::User {
        user_id: stage.admin.user_id(),
    };
    tree.grant(pages.team.list, admin, FULL).await?;
    let (by_admin, _) = tree.invite(pages.child, VIEW, &stage.world.a.admin).await?;
    let (by_owner, _) = tree.invite(pages.child, VIEW, owner).await?;
    // Also to a page further down, and not to one that stays where it is.
    let deeper = tree.page(below(pages.child), "Deeper").await?;
    let (_, _) = tree.invite(deeper, VIEW, &stage.world.both).await?;
    let (stays, _) = tree.invite(pages.root, VIEW, &stage.world.a.admin).await?;
    let to = last_in(pages.empty.top(), ACCEPT);
    stage.db.move_page(&stage.owner, pages.child, &to).await?;
    let left = "SELECT id FROM invites WHERE page_id IS NOT NULL AND page_id <> $1 ORDER BY id";
    let left: Vec<Uuid> = sqlx::query_scalar(left)
        .bind(pages.restricted.0)
        .fetch_all(stage.test_db.pool())
        .await?;
    assert_eq!(left, [by_owner.0, stays.0]);
    assert_ne!(by_admin, by_owner);
    stage.close().await
}

/// A program for one space takes nothing in or out of it, and nothing to where more people read.
#[tokio::test]
async fn a_program_for_one_space_moves_pages_within_it() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let program = stage.program_for(pages.team.id).await?;
    for (page, to, code) in [
        (pages.child, pages.private.top(), ApiErrorCode::NotFound),
        (pages.diary, pages.team.top(), ApiErrorCode::NotFound),
        (pages.child, below(pages.extended), ApiErrorCode::Forbidden),
        (pages.extended, pages.team.top(), ApiErrorCode::Forbidden),
        (pages.restricted, pages.team.top(), ApiErrorCode::NotFound),
    ] {
        let moved = stage
            .db
            .move_page(&program, page, &last_in(to, ACCEPT))
            .await;
        assert_eq!(refused_as(moved), Some(code), "{page:?} to {to:?}");
    }
    let to = last_in(pages.team.top(), ASK);
    let moved = stage.db.move_page(&program, pages.child, &to).await?;
    assert_eq!(moved.node.placement, Placement::Root);
    stage.close().await
}

/// As many people as before are not the same people. Whoever moves the page is told their names, which they see in the
/// list of the page as well, and hears nothing if the page takes its access from where it did.
#[tokio::test]
async fn a_move_says_who_has_come_and_who_has_gone() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, a, pages) = (&stage.db, &stage.world.a, &stage.pages);
    let tree = Tree::new(&stage.test_db, a);
    // The member reads both, one with the admin, and the other with the guest.
    let from = pages.restricted;
    let party = tree.page(pages.closed.top(), "Party").await?;
    let list = tree.restrict(party).await?;
    for (list, person, level) in [
        (pages.restricted_list, &a.admin, AccessLevel::View),
        (list, &a.member, AccessLevel::Full),
        (list, &a.guest, AccessLevel::View),
    ] {
        let grantee = Grantee::User { user_id: person.id };
        tree.grant(list, grantee, level).await?;
    }
    let bonus = stage
        .create(&stage.member, NewPlace::last_in(below(from)), "Bonus")
        .await?;
    let page = bonus.node.id;
    let ids = |changed: &ChangedPeople| {
        assert_eq!(changed.others, 0);
        let people = changed.people.iter();
        people.map(|it| it.person.user_id).collect::<Vec<_>>()
    };
    let there = last_in(below(party), ACCEPT);
    let moved = db.move_page(&stage.member, page, &there).await?;
    let readers = moved.readers.context("nothing is said")?;
    assert_eq!((readers.before, readers.after), (2, 2));
    assert_eq!(ids(&readers.gained), [a.guest.id]);
    assert_eq!(ids(&readers.lost), [a.admin.id]);
    let [guest] = &readers.gained.people[..] else {
        anyhow::bail!("one of them");
    };
    assert!(!guest.person.display_name.as_str().is_empty());
    assert_eq!(
        (guest.before, guest.after),
        (GivenLevel::None, GivenLevel::View)
    );

    // Taken out of the trash into another place, it is a move as well.
    db.trash_page(&stage.member, page).await?;
    let back = PageRestore::Into(PageMove {
        place: NewPlace::last_in(below(from)),
        access_change: ACCEPT,
    });
    let restored = db.restore_page(&stage.member, page, &back).await?;
    let readers = restored.readers.context("nothing is said")?;
    assert_eq!(ids(&readers.gained), [a.admin.id]);
    assert_eq!(ids(&readers.lost), [a.guest.id]);

    let first = PageMove {
        place: NewPlace::first_in(below(from)),
        access_change: ASK,
    };
    let within = db.move_page(&stage.member, page, &first).await?;
    assert_eq!(within.readers, None);
    db.trash_page(&stage.member, page).await?;
    let original = PageRestore::Original;
    let restored = db.restore_page(&stage.member, page, &original).await?;
    assert_eq!(restored.readers, None);
    stage.close().await
}
