//! The files of pages, and their bytes.

mod ahead;
mod clean_up;
mod copy;
mod inspecting;
mod once;
mod order;
mod quota;
mod store;
mod support;
mod unsaid;
mod upload;

use anyhow::Result;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};

/// So that a test which reads it and fails is not looking for a fault in the wrong place.
#[tokio::test]
async fn the_file_of_the_fixtures_is_whole() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let bodies = BodyWorld::create(&db, &world.a, &pages).await?;
    let found: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT c.data FROM files f
           JOIN blobs b ON b.workspace_id = f.workspace_id AND b.id = f.blob_id
           JOIN blob_chunks c ON c.workspace_id = b.workspace_id AND c.blob_id = b.id
          WHERE f.id = $1 AND f.page_id = $2 AND b.state = 'ready'
            AND b.sha256 = sha256(c.data) AND b.size_bytes = octet_length(c.data)",
    )
    .bind(bodies.file.0)
    .bind(pages.extended.0)
    .fetch_all(db.pool())
    .await?;
    assert_eq!(found, [bodies.file_content]);
    db.close().await
}
