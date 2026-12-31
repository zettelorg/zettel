//! Deleting for good, and what is not the caller's to delete.

use anyhow::{Context as _, Result};
use uuid::Uuid;
use zettel_api::{
    ApiErrorCode, Grantee, NewPlace, PageId, PageRestore, PageState, PartOf, Placement,
    RestorePlace,
};
use zettel_test_support::fixtures::Tree;

use super::support::{EDIT, FULL, Stage, VIEW, announced, below, gone, refusal, same_list};
use crate::support::refused_as;

#[tokio::test]
async fn a_page_goes_for_good_with_all_that_belongs_to_it() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db, pages, owner, ..
    } = &stage;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    tree.keep(&stage.world.a.member, pages.extended).await?;
    let by = &stage.world.a.owner;
    tree.invite(pages.extended, VIEW, by).await?;
    db.trash_page(owner, pages.extended).await?;
    let mut signals = db.signals();
    db.delete_page(owner, pages.extended).await?;
    let told = [gone(pages.extended_list, &[pages.extended])];
    assert_eq!(announced(&mut signals)?, told);
    let left: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM pages WHERE id = $1
         UNION ALL SELECT id FROM access_lists WHERE page_id = $1 OR id = $2
         UNION ALL SELECT access_list_id FROM access_grants WHERE access_list_id = $2
         UNION ALL SELECT page_id FROM page_favorites WHERE page_id = $1
         UNION ALL SELECT page_id FROM page_visits WHERE page_id = $1
         UNION ALL SELECT page_id FROM invites WHERE page_id = $1",
    )
    .bind(pages.extended.0)
    .bind(pages.extended_list.0)
    .fetch_all(stage.test_db.pool())
    .await?;
    assert_eq!(left.len(), 0, "{left:?}");
    let again = db.delete_page(owner, pages.extended).await;
    assert_eq!(refused_as(again), Some(ApiErrorCode::NotFound));
    stage.close().await
}

#[tokio::test]
async fn it_takes_full_access_to_a_page_in_the_trash() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages) = (&stage.db, &stage.pages);
    let live = db.delete_page(&stage.owner, pages.root).await;
    assert_eq!(refused_as(live), Some(ApiErrorCode::Conflict));
    let editor = db.delete_page(&stage.member, pages.trashed).await;
    assert_eq!(refused_as(editor), Some(ApiErrorCode::Forbidden));
    let unknown = refusal(db.delete_page(&stage.owner, PageId::generate()).await);
    assert!(unknown.is_some());
    let hidden = db.delete_page(&stage.owner, pages.restricted).await;
    assert_eq!(refusal(hidden), unknown);
    db.delete_page(&stage.owner, pages.trashed).await?;
    stage.close().await
}

/// `Plan` holds `Budget`, and that `Salaries`, which is the member's own, with two pages below. One of
/// them went to the trash on its own before, the other together with `Plan`. The admin has a page below
/// `Plan` as well.
#[tokio::test]
async fn pages_of_other_people_stay_in_the_trash() -> Result<()> {
    let stage = Stage::new().await?;
    let Stage {
        db,
        pages,
        owner,
        member,
        ..
    } = &stage;
    let tree = Tree::new(&stage.test_db, &stage.world.a);
    let mine = tree.page(below(pages.root), "Mine").await?;
    let list = tree.restrict(mine).await?;
    let user_id = stage.admin.user_id();
    tree.grant(list, Grantee::User { user_id }, FULL).await?;
    // To edit a page of somebody else's is not enough to delete it.
    let user_id = owner.user_id();
    tree.grant(list, Grantee::User { user_id }, EDIT).await?;
    let salaries = below(pages.restricted);
    let early = stage
        .create(member, NewPlace::last_in(salaries), "Early")
        .await?;
    let late = stage
        .create(member, NewPlace::last_in(salaries), "Late")
        .await?;
    let (early, late) = (early.node.id, late.node.id);
    db.trash_page(member, early).await?;
    db.trash_page(owner, pages.root).await?;
    let mut signals = db.signals();
    db.delete_page(owner, pages.root).await?;

    let told = announced(&mut signals)?;
    for signal in [
        same_list(pages.restricted_list, &[pages.restricted]),
        same_list(list, &[mine]),
        gone(pages.team.list, &[pages.root, pages.child]),
        gone(pages.extended_list, &[pages.extended]),
    ] {
        assert!(told.contains(&signal), "{signal:?}: {told:?}");
    }
    assert_eq!(told.len(), 4, "{told:?}");

    let trash = db.trash(member, PartOf::default()).await?.items;
    let mut shown: Vec<_> = trash
        .iter()
        .map(|page| (page.title.as_str(), page.restore))
        .collect();
    shown.sort_by_key(|line| line.0);
    // `Early` is still something of its own, in a page that is in the trash.
    let expected = [
        ("Early", RestorePlace::Choose),
        ("Old plan", RestorePlace::Original),
        ("Salaries", RestorePlace::Original),
    ];
    assert_eq!(shown, expected);
    let top = stage.titles(pages.team.top()).await?;
    let (first, kept) = top.split_at(2);
    assert_eq!(first, ["Old plan", "Left behind"]);
    let mut kept = kept.to_vec();
    kept.sort();
    assert_eq!(kept, ["Mine", "Salaries"]);
    // The owner sees what they may edit, and is told of nothing else that is left.
    assert_eq!(stage.read(owner, pages.restricted).await, None);
    let trash = db.trash(owner, PartOf::default()).await?.items;
    let mut shown: Vec<_> = trash.iter().map(|page| page.title.as_str()).collect();
    shown.sort_unstable();
    assert_eq!(shown, ["Mine", "Old plan"]);

    let restored = db.restore_page(member, pages.restricted, &PageRestore::Original);
    let restored = restored.await?;
    assert_eq!(
        (restored.node.placement, restored.node.level),
        (Placement::Root, FULL)
    );
    for (page, is_live) in [(late, true), (early, false)] {
        let page = stage.read(member, page).await.context("it is theirs")?;
        assert_eq!(page.state == PageState::Live, is_live, "{page:?}");
    }
    db.restore_page(member, early, &PageRestore::Original)
        .await?;
    assert_eq!(stage.titles(salaries).await?, ["Early", "Late"]);
    stage.close().await
}

/// A page that somebody put in the trash with one above it, and only that page.
#[tokio::test]
async fn a_part_of_what_went_to_the_trash_goes_by_itself() -> Result<()> {
    let stage = Stage::new().await?;
    let (db, pages, owner) = (&stage.db, &stage.pages, &stage.owner);
    db.trash_page(owner, pages.root).await?;
    db.delete_page(owner, pages.child).await?;
    assert_eq!(stage.read(owner, pages.child).await, None);
    // The member's page was below that one, and is the only one that went to the top.
    let restricted = stage.read(&stage.member, pages.restricted).await;
    assert_eq!(
        restricted.map(|page| page.node.placement),
        Some(Placement::Root)
    );
    db.restore_page(owner, pages.root, &PageRestore::Original)
        .await?;
    assert_eq!(stage.titles(below(pages.root)).await?, ["Notes for Gus"]);
    let restricted = stage.read(&stage.member, pages.restricted).await;
    assert!(restricted.is_some_and(|page| page.state != PageState::Live));
    stage.close().await
}
