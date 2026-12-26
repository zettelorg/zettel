//! How many people read something.

use anyhow::{Context as _, Result};
use zettel_api::{AccessLevel, ApiErrorCode, Audience, Grantee, PageId, WorkspaceRole};
use zettel_test_support::fixtures::{PageWorld, Tree};

use super::person;
use crate::support::{refused_as, scope, world};

fn numbers(found: &Audience) -> (Option<&str>, u32, u32) {
    let space = found.space.as_ref().map(|name| name.as_str());
    (space, found.readers, found.guests)
}

/// The numbers are those of whoever really gets in, asked one by one.
#[tokio::test]
async fn the_audience_of_a_page_is_everybody_who_can_open_it() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let people = [&a.owner, &a.admin, &a.member, &a.guest, &world.both];
    let mut seen = 0;
    for page in [
        pages.root,
        pages.child,
        pages.restricted,
        pages.extended,
        pages.trashed,
        pages.shared,
        pages.diary,
    ] {
        let mut readers = Vec::new();
        for actor in people {
            let Ok(scope) = scope(&db, actor, a.id).await else {
                continue;
            };
            let opens = db.page_access(&scope, page, AccessLevel::View).await;
            let counted = db.page_audience(&scope, page).await;
            if opens.is_ok() {
                readers.push((scope.shown_role(), counted?));
            } else {
                assert_eq!(refused_as(counted), Some(ApiErrorCode::NotFound));
            }
        }
        let guests = readers
            .iter()
            .filter(|(role, _)| *role == WorkspaceRole::Guest);
        let expected = (
            u32::try_from(readers.len())?,
            u32::try_from(guests.count())?,
        );
        for (_, found) in &readers {
            assert_eq!((found.readers, found.guests), expected, "{page:?}");
            seen += 1;
        }
    }
    assert!(seen > 15, "{seen}");
    test_db.close().await
}

#[tokio::test]
async fn somebody_counts_once_whatever_way_they_have_in() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let tree = Tree::new(&test_db, a);
    let space = tree.team_space("Trip").await?;
    let page = tree.page(space.top(), "Packing").await?;
    let list = tree.extend(page).await?;
    let owner = scope(&db, &a.owner, a.id).await?;
    tree.grant(space.list, person(&a.owner), AccessLevel::Full)
        .await?;
    let before = db.page_audience(&owner, page).await?;
    assert_eq!(numbers(&before), (Some("Trip"), 1, 0));

    let ana = a.person(&test_db, "ana", WorkspaceRole::Member).await?;
    let gus = a.person(&test_db, "gus", WorkspaceRole::Guest).await?;
    for (group, on) in [("Family", space.list), ("Hikers", list)] {
        let group = db
            .create_group(&owner, &group.to_owned().try_into()?)
            .await?;
        db.add_group_member(&owner, group.id, ana.id).await?;
        db.add_group_member(&owner, group.id, gus.id).await?;
        let group = Grantee::Group { group_id: group.id };
        tree.grant(on, group, AccessLevel::View).await?;
    }
    tree.grant(list, person(&ana), AccessLevel::Edit).await?;
    let both_ways = db.page_audience(&owner, page).await?;
    assert_eq!(numbers(&both_ways), (Some("Trip"), 3, 1));
    let of_the_space = db.space_audience(&owner, space.id).await?;
    assert_eq!(numbers(&of_the_space), (Some("Trip"), 3, 1));

    // Otherwise the number would tell that an account was disabled.
    sqlx::query("UPDATE users SET disabled_at = now() WHERE id = $1")
        .bind(gus.id.0)
        .execute(test_db.pool())
        .await?;
    let found = db.page_audience(&owner, page).await?;
    assert_eq!(numbers(&found), (Some("Trip"), 3, 1));
    test_db.close().await
}

/// The name of a space is not for somebody who only got one page in it.
#[tokio::test]
async fn a_space_that_the_reader_cannot_open_is_not_named() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&test_db, a).await?;
    let member = scope(&db, &a.member, a.id).await?;
    let found = db.page_audience(&member, pages.shared).await?;
    assert_eq!(numbers(&found), (None, 2, 0));
    let space = db.space_audience(&member, pages.closed.id).await;
    assert_eq!(refused_as(space), Some(ApiErrorCode::NotFound));
    let nowhere = db.page_audience(&member, PageId::generate()).await;
    assert_eq!(refused_as(nowhere), Some(ApiErrorCode::NotFound));

    let admin = scope(&db, &a.admin, a.id).await?;
    let found = db.page_audience(&admin, pages.shared).await?;
    let name = found.space.context("the admin can open it")?;
    assert_eq!(name.as_str(), "Board");
    test_db.close().await
}
