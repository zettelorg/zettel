//! That the pages of the fixtures are what they say, so that a test which fails is not looking for a fault
//! in the wrong place.

use anyhow::Result;
use uuid::Uuid;
use zettel_api::{Block, PageId};
use zettel_doc::blocks::read;
use zettel_doc::engine::{ClientId, DocEngine as _, LoadError, OctoEngine, Stored};
use zettel_doc::schema::engine_config;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World, paragraph};

async fn load(db: &TestDb, page: PageId) -> Result<Result<Vec<Block>, LoadError>> {
    let snapshot: Vec<u8> = sqlx::query_scalar("SELECT snapshot FROM page_doc WHERE page_id = $1")
        .bind(page.0)
        .fetch_one(db.pool())
        .await?;
    let log: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT u.data FROM page_doc_update u JOIN page_doc d USING (workspace_id, page_id, generation)
          WHERE page_id = $1 AND u.seq > d.snapshot_seq ORDER BY u.seq",
    )
    .bind(page.0)
    .fetch_all(db.pool())
    .await?;
    let stored = Stored {
        snapshot: Some(&snapshot),
        log: log.iter().map(Vec::as_slice).collect(),
    };
    Ok(
        match OctoEngine::load(ClientId::random(), &stored, engine_config()) {
            Ok(page) => Ok(read(&page.tree()?)),
            Err(error) => Err(error),
        },
    )
}

fn contents(blocks: &[Block]) -> Vec<&zettel_api::BlockContent> {
    blocks.iter().map(|block| &block.content).collect()
}

#[tokio::test]
async fn the_pages_hold_what_they_say() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    // Two workspaces, as the sweep of the server has them.
    for workspace in [&world.a, &world.b] {
        let pages = PageWorld::create(&db, workspace).await?;
        let bodies = BodyWorld::create(&db, workspace, &pages).await?;
        assert_eq!(
            load(&db, pages.extended).await?.as_ref(),
            Ok(&bodies.written)
        );
        let lines = BodyWorld::LINES.map(paragraph);
        let typed = load(&db, pages.child).await?;
        assert_eq!(typed.as_deref().map(contents), Ok(contents(&lines)));
        assert!(load(&db, bodies.damaged).await?.is_err());
        let recovered = load(&db, pages.root).await?;
        let expected = [paragraph("The plan")];
        assert_eq!(recovered.as_deref().map(contents), Ok(contents(&expected)));

        for (page, point) in [
            (pages.extended, bodies.written_at),
            (bodies.damaged, bodies.last_good),
        ] {
            let (generation, seq, writer) = point.parts();
            let projected: Vec<(Uuid, String)> = sqlx::query_as(
                "SELECT writer, blocks::text FROM page_projection
                  WHERE page_id = $1 AND generation = $2 AND seq = $3",
            )
            .bind(page.0)
            .bind(i32::try_from(generation)?)
            .bind(i64::from(seq))
            .fetch_all(db.pool())
            .await?;
            let [(by, blocks)] = &projected[..] else {
                anyhow::bail!("not projected once: {projected:?}");
            };
            assert_eq!(*by, writer);
            assert!(!serde_json::from_str::<Vec<Block>>(blocks)?.is_empty());
        }
    }
    db.close().await
}
