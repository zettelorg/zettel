//! Making pages, and where they go.

use anyhow::{Context as _, Result};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, Icon, NewPlace, PageDraft, ParentRef, Placement, TokenScope};
use zettel_db::{PageSet, WorkspaceSignal};

use super::support::{EDIT, Stage, announced, below, new, refusal, same_list};
use crate::support::{refused_as, token_scope};

#[tokio::test]
async fn a_new_page_is_where_and_what_was_asked_for() -> Result<()> {
    let stage = Stage::new().await?;
    let root = stage.pages.root;
    let mut signals = stage.db.signals();
    let icon = Some(Icon::try_from("\u{1f41f}".to_owned())?);
    let asked = PageDraft {
        icon: icon.clone(),
        markdown: None,
        ..new(NewPlace::last_in(below(root)), "  Fish ")?
    };
    let page = stage.db.create_page(&stage.member, &asked).await?.page;
    let node = &page.node;
    assert_eq!((node.title.as_str(), &node.icon), ("Fish", &icon));
    assert_eq!(
        (node.placement, node.level),
        (Placement::Child { parent_id: root }, EDIT)
    );
    let creator = page.created_by.as_ref().map(|person| person.user_id);
    assert_eq!(creator, Some(stage.member.user_id()));
    assert_eq!(page.created_at, node.updated_at);
    let appeared = PageSet::Appeared {
        after: stage.pages.team.list,
        page_ids: vec![node.id],
    };
    assert_eq!(announced(&mut signals)?, [WorkspaceSignal::Pages(appeared)]);
    assert_eq!(
        stage
            .read(&stage.owner, node.id)
            .await
            .map(|p| p.created_at),
        Some(page.created_at)
    );
    assert_eq!(stage.read(&stage.guest, node.id).await, None);
    stage.close().await
}

/// The list is the one of the place, whatever it is, and Postgres checks it at the commit.
#[tokio::test]
async fn a_new_page_is_read_by_those_who_read_what_it_is_in() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        pages,
        member,
        owner,
        guest,
        ..
    } = &stage;
    for (parent, by, is_read) in [
        (pages.team.top(), member, [true, true, false]),
        (below(pages.extended), member, [true, true, true]),
        (below(pages.restricted), member, [false, true, false]),
        (below(pages.shared), member, [false, true, false]),
        (pages.private.top(), member, [false, true, false]),
    ] {
        let page = stage.create(by, NewPlace::first_in(parent), "New");
        let page = page.await?.node.id;
        let mut read = [false; 3];
        for (reader, read) in [owner, member, guest].into_iter().zip(&mut read) {
            *read = stage.read(reader, page).await.is_some();
        }
        assert_eq!(read, is_read, "{parent:?}");
    }
    stage.close().await
}

#[tokio::test]
async fn pages_go_first_last_before_and_after() -> Result<()> {
    let stage = Stage::new().await?;
    let top = stage.pages.empty.top();
    let make = async |place, title: &str| {
        let made = stage.create(&stage.owner, place, title).await?;
        anyhow::Ok(made.node.id)
    };
    let b = make(NewPlace::last_in(top), "b").await?;
    make(NewPlace::first_in(top), "a").await?;
    let d = make(NewPlace::last_in(top), "d").await?;
    make(NewPlace::before(d), "c2").await?;
    make(NewPlace::after(b), "c1").await?;
    assert_eq!(stage.titles(top).await?, ["a", "b", "c1", "c2", "d"]);
    stage.close().await
}

/// `General` has `Plan`, then `Old plan`, which is in the trash, and then `Left behind`, which nobody
/// can see.
#[tokio::test]
async fn hidden_and_trashed_siblings_keep_their_places() -> Result<()> {
    let stage = Stage::new().await?;
    let top = stage.pages.team.top();
    let page_id = stage.pages.root;
    for (place, title) in [
        (NewPlace::after(page_id), "next"),
        (NewPlace::last_in(top), "last"),
    ] {
        stage.create(&stage.member, place, title).await?;
    }
    let order = ["Plan", "next", "Old plan", "Left behind", "last"];
    assert_eq!(stage.titles(top).await?, order);
    stage.close().await
}

/// Each of these would tell somebody that a page exists, or where it is.
#[tokio::test]
async fn a_neighbour_that_is_not_there_cannot_be_told_from_one_that_is_hidden() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let unknown = zettel_api::PageId::generate();
    let mut refusals = Vec::new();
    for page_id in [unknown, pages.orphaned] {
        for place in [NewPlace::before(page_id), NewPlace::after(page_id)] {
            let made = stage.create(&stage.member, place, "x");
            refusals.push(refusal(made.await));
        }
    }
    let first = refusals[0].context("it is made")?;
    assert_eq!(first.code, ApiErrorCode::BadRequest);
    refusals.dedup();
    assert_eq!(refusals, [Some(first)]);
    // They see this one, and that it is in something that they cannot see: the tree says so.
    for place in [
        NewPlace::before(pages.shared),
        NewPlace::after(pages.shared),
    ] {
        let made = stage.create(&stage.member, place, "x").await;
        assert_eq!(refused_as(made), Some(ApiErrorCode::Forbidden));
    }
    stage.close().await
}

#[tokio::test]
async fn a_place_has_to_be_there_and_to_be_the_callers_to_change() -> Result<()> {
    let stage = Stage::new().await?;
    let pages = &stage.pages;
    let space_id = zettel_api::SpaceId::generate();
    for (who, parent, code) in [
        (
            &stage.member,
            below(pages.trashed),
            ApiErrorCode::PageTrashed,
        ),
        (
            &stage.owner,
            below(pages.restricted),
            ApiErrorCode::NotFound,
        ),
        (&stage.member, pages.closed.top(), ApiErrorCode::NotFound),
        (
            &stage.member,
            ParentRef::Space { space_id },
            ApiErrorCode::NotFound,
        ),
        (&stage.guest, below(pages.extended), ApiErrorCode::Forbidden),
        (&stage.guest, pages.team.top(), ApiErrorCode::NotFound),
    ] {
        let made = stage.create(who, NewPlace::last_in(parent), "x");
        assert_eq!(refused_as(made.await), Some(code), "{parent:?}");
    }
    stage.close().await
}

/// Whoever sends a text with a new page is asked about the place first. The answer has to be the one that they get when
/// the page is made.
#[tokio::test]
async fn whether_a_page_may_be_made_is_said_as_when_it_is_made() -> Result<()> {
    let stage = Stage::new().await?;
    let (pages, a) = (&stage.pages, &stage.world.a);
    let reads = token_scope(&stage.test_db, &stage.db, a, &a.member, TokenScope::Read);
    let (reads, confined) = (reads.await?, stage.program_for(pages.team.id).await?);
    let space_id = zettel_api::SpaceId::generate();
    let (mut allowed, mut refused) = (0, 0);
    for who in [
        &stage.owner,
        &stage.admin,
        &stage.member,
        &stage.guest,
        &reads,
        &confined,
    ] {
        let mut places = Vec::new();
        for parent in [
            pages.team.top(),
            pages.closed.top(),
            pages.private.top(),
            ParentRef::Space { space_id },
            below(pages.root),
            below(pages.restricted),
            below(pages.extended),
            below(pages.trashed),
            below(pages.shared),
            below(zettel_api::PageId::generate()),
        ] {
            places.push(NewPlace::last_in(parent));
        }
        // What a page is in that somebody sees is not always something that they see.
        for page_id in [
            pages.root,
            pages.child,
            pages.restricted,
            pages.extended,
            pages.trashed,
            pages.shared,
            zettel_api::PageId::generate(),
        ] {
            places.push(NewPlace::before(page_id));
            places.push(NewPlace::after(page_id));
        }
        for place in places {
            let said = refusal(stage.db.may_create_in(who, place).await);
            let made = refusal(stage.create(who, place, "x").await);
            assert_eq!(said, made, "{who:?} at {place:?}");
            if said.is_none() {
                allowed += 1;
            } else {
                refused += 1;
            }
        }
    }
    assert!(allowed > 10 && refused > 20, "{allowed} and {refused}");
    stage.close().await
}

/// Somebody else writes in the workspace, and does not end before the answer is there.
#[tokio::test]
async fn whoever_asks_about_a_place_waits_for_nobody() -> Result<()> {
    let stage = Stage::new().await?;
    let mut writer = stage.test_db.pool().begin().await?;
    let locked = sqlx::query("SELECT 1 FROM workspaces WHERE id = $1 FOR NO KEY UPDATE")
        .bind(stage.world.a.id.0)
        .execute(&mut *writer);
    assert_eq!(locked.await?.rows_affected(), 1);
    for place in [
        NewPlace::last_in(stage.pages.team.top()),
        NewPlace::before(stage.pages.root),
    ] {
        stage.db.may_create_in(&stage.member, place).await?;
    }
    writer.rollback().await?;
    stage.close().await
}

#[tokio::test]
async fn a_guest_who_may_edit_a_page_makes_pages_below_it_and_nowhere_else() -> Result<()> {
    let stage = Stage::new().await?;
    let raise = "UPDATE access_grants SET level = 40 WHERE user_id = $1";
    crate::support::run(stage.test_db.pool(), raise, &stage.world.a.guest).await?;
    let extended = below(stage.pages.extended);
    let made = stage.create(&stage.guest, NewPlace::last_in(extended), "Mine");
    // They see neither the space nor what else is in it.
    let node = made.await?.node;
    assert_eq!((node.space_id, node.level), (None, EDIT));
    for parent in [stage.pages.team.top(), below(stage.pages.root)] {
        let made = stage.create(&stage.guest, NewPlace::last_in(parent), "x");
        assert_eq!(refused_as(made.await), Some(ApiErrorCode::NotFound));
    }
    stage.close().await
}

#[tokio::test]
async fn pages_that_are_made_at_once_are_all_there_in_some_order() -> Result<()> {
    let stage = Stage::new().await?;
    let top = stage.pages.empty.top();
    let mut makers = JoinSet::new();
    for index in 0..6 {
        let (db, owner) = (stage.db.clone(), stage.owner.clone());
        let new = new(NewPlace::first_in(top), &format!("p{index}"))?;
        makers.spawn(async move { db.create_page(&owner, &new).await });
    }
    let made = makers.join_all().await;
    let mut positions = Vec::new();
    for page in made {
        positions.push(
            page?
                .page
                .node
                .position
                .context("the owner sees the space")?,
        );
    }
    positions.sort();
    positions.dedup();
    assert_eq!(positions.len(), 6);
    stage.close().await
}

/// Always into the same gap, until the positions would get too long. A hidden and a trashed page are in
/// the way of the new ones.
#[tokio::test]
async fn a_full_gap_gives_everybody_a_new_position_and_nobody_another_place() -> Result<()> {
    let stage = Stage::new().await?;
    let top = stage.pages.team.top();
    let (db, member) = (&stage.db, &stage.member);
    let last_of_all = "UPDATE pages SET position = $2 WHERE id = $1";
    let long = format!("a0{}", "0".repeat(60) + "1");
    sqlx::query(last_of_all)
        .bind(stage.pages.trashed.0)
        .bind(&long)
        .execute(stage.test_db.pool())
        .await?;
    let mut signals = db.signals();
    let page_id = stage.pages.root;
    let mut made = Vec::new();
    for index in 0..12 {
        let title = format!("p{index}");
        let page = stage.create(member, NewPlace::after(page_id), &title);
        made.push(page.await?.node.id);
        let signals = announced(&mut signals)?;
        let lengths: Vec<i32> = sqlx::query_scalar("SELECT length(position) FROM pages")
            .fetch_all(stage.test_db.pool())
            .await?;
        if signals.len() > 1 {
            assert!(lengths.iter().all(|length| *length < 10), "{lengths:?}");
            let (others, orphaned) = (&made[..made.len() - 1], stage.pages.orphaned);
            for expected in [
                same_list(stage.pages.team.list, others),
                same_list(stage.pages.orphaned_list, &[orphaned]),
            ] {
                assert!(signals.contains(&expected), "{expected:?}: {signals:?}");
            }
            let mut titles: Vec<String> = (0..=index).rev().map(|i| format!("p{i}")).collect();
            titles.insert(0, "Plan".to_owned());
            titles.extend(["Old plan".to_owned(), "Left behind".to_owned()]);
            assert_eq!(stage.titles(top).await?, titles);
            assert!(index > 0, "the first one does not need it");
            return stage.close().await;
        }
    }
    panic!("the positions grow without end");
}

/// A program for one space puts nothing where other people than its readers would read it.
#[tokio::test]
async fn a_program_for_one_space_makes_pages_there_only() -> Result<()> {
    let stage = Stage::new().await?;
    let program = stage.program_for(stage.pages.team.id).await?;
    let pages = &stage.pages;
    let made = stage.create(&program, NewPlace::last_in(below(pages.root)), "x");
    assert_eq!(made.await?.node.level, EDIT);
    for (place, code) in [
        (
            NewPlace::last_in(below(pages.extended)),
            ApiErrorCode::Forbidden,
        ),
        (
            NewPlace::last_in(below(pages.restricted)),
            ApiErrorCode::NotFound,
        ),
        (
            NewPlace::last_in(pages.private.top()),
            ApiErrorCode::NotFound,
        ),
        (NewPlace::after(pages.restricted), ApiErrorCode::BadRequest),
    ] {
        let made = stage.create(&program, place, "x");
        assert_eq!(refused_as(made.await), Some(code), "{place:?}");
    }
    stage.close().await
}
