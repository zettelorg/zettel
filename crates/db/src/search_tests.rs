use anyhow::Result;
use uuid::Uuid;
use zettel_api::PageId;
use zettel_test_support::fixtures::PageWorld;

use super::*;
use crate::write::tests::{scope, world};

#[tokio::test]
async fn search_is_told_of_these_pages_and_of_no_others() -> Result<()> {
    let (test_db, world, db) = world().await?;
    let pages = PageWorld::create(&test_db, &world.a).await?;
    let elsewhere = PageWorld::create(&test_db, &world.b).await?;
    let versions = async || {
        let sql = "SELECT id, search_version FROM pages ORDER BY id";
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(sql).fetch_all(&db.pool).await?;
        anyhow::Ok(rows)
    };
    let before = versions().await?;
    let owner = scope(&db, &world.a.owner, world.a.id).await?;
    let mut tx = db.write_in(&owner).await?;
    // The last one is in another workspace, where this transaction has nothing to say.
    let touched = [pages.root, pages.trashed, elsewhere.root];
    touch_search(&mut tx, &touched).await?;
    tx.commit().await?;

    let after = versions().await?.into_iter();
    let changed = after
        .zip(before)
        .filter(|(after, before)| after != before)
        .map(|(after, _)| PageId(after.0));
    let mut expected = [pages.root, pages.trashed];
    expected.sort_unstable();
    assert_eq!(changed.collect::<Vec<_>>(), expected);
    test_db.close().await
}
