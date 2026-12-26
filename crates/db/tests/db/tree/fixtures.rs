//! The fixtures that the tests of pages stand on make what the server could have made.

use anyhow::Result;
use uuid::Uuid;
use zettel_api::ParentRef;
use zettel_test_support::fixtures::{PageWorld, Tree};

use crate::support::world;

#[tokio::test]
async fn nothing_is_live_below_a_page_in_the_trash() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let tree = Tree::new(&test_db, &world.a);
    let page_id = pages.trashed;
    let below = tree.page(ParentRef::Page { page_id }, "Late").await;
    assert!(below.is_err(), "{below:?}");
    test_db.close().await
}

#[tokio::test]
async fn pages_say_who_made_them_and_who_put_them_in_the_trash() -> Result<()> {
    let (test_db, world, _) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let (owner, member) = (world.a.owner.id.0, world.a.member.id.0);
    for (page, made_by, trashed_by) in [
        (pages.root, owner, None),
        (pages.diary, member, None),
        (pages.trashed, owner, Some(member)),
        (pages.trashed_child, owner, Some(member)),
    ] {
        let found: (Option<Uuid>, Option<Uuid>) =
            sqlx::query_as("SELECT created_by, trashed_by FROM pages WHERE id = $1")
                .bind(page.0)
                .fetch_one(test_db.pool())
                .await?;
        assert_eq!(found, (Some(made_by), trashed_by));
    }
    test_db.close().await
}
