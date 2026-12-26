//! The tables of page bodies, and a server that had pages before it had these.

use anyhow::Result;
use sqlx::PgPool;
use uuid::Uuid;
use zettel_doc::engine::{ClientId, DocEngine as _, Edit, Element, OctoEngine, Stored, TextRun};
use zettel_doc::schema::engine_config;
use zettel_test_support::fixtures::{PageWorld, World};
use zettel_test_support::{MIGRATOR, TestDb};

/// The last migration before those of page bodies.
const BEFORE: i64 = 20_261_226_000_400;

async fn page_ids(pool: &PgPool) -> Result<Vec<Uuid>> {
    let ids = sqlx::query_scalar("SELECT id FROM pages ORDER BY id");
    Ok(ids.fetch_all(pool).await?)
}

#[tokio::test]
async fn pages_from_before_stay_and_are_empty() -> Result<()> {
    let db = TestDb::new().await?;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(db.pool())
        .await?;
    MIGRATOR.run_to(BEFORE, db.pool()).await?;
    let world = World::create(&db).await?;
    PageWorld::create(&db, &world.a).await?;
    let before = page_ids(db.pool()).await?;
    assert!(before.len() > 5, "{before:?}");

    MIGRATOR.run(db.pool()).await?;
    assert_eq!(page_ids(db.pool()).await?, before);
    // What a page gets when it is first opened for editing.
    let snapshots: Vec<Vec<u8>> = sqlx::query_scalar(
        "INSERT INTO page_doc (workspace_id, page_id, schema_version)
         SELECT workspace_id, id, 1 FROM pages RETURNING snapshot",
    )
    .fetch_all(db.pool())
    .await?;
    assert_eq!(snapshots.len(), before.len());
    for snapshot in &snapshots {
        let stored = Stored {
            snapshot: Some(snapshot),
            log: Vec::new(),
        };
        let page = OctoEngine::load(ClientId::random(), &stored, engine_config())?;
        assert!(page.tree()?.children.is_empty());
    }
    db.close().await
}

/// A document may hold it, and Postgres takes it in no `TEXT`.
#[tokio::test]
async fn a_note_may_hold_every_character_that_a_document_may() -> Result<()> {
    let text = "a\0b";
    let mut page = OctoEngine::create(ClientId::random(), engine_config())?;
    let block = Element::new("textBlock").with_child(TextRun::new(text));
    let nodes = vec![block.into()];
    page.edit(page.revision(), &Edit::ReplaceAll { nodes })?;
    assert!(format!("{:?}", page.tree()?).contains("a\\0b"));

    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    PageWorld::create(&db, &world.a).await?;
    let clocks = |starts: Vec<i64>, ends: Vec<i64>| {
        sqlx::query_scalar::<_, Vec<u8>>(
            "WITH opened AS (
               INSERT INTO page_doc (workspace_id, page_id, schema_version)
               SELECT workspace_id, id, 1 FROM pages LIMIT 1 RETURNING workspace_id, page_id
             ) INSERT INTO page_doc_unseen
                      (workspace_id, page_id, generation, client_id, clock, starts, ends, text)
               SELECT workspace_id, page_id, 1, 9007199254740991, 5, $1, $2, $3 FROM opened
               RETURNING text",
        )
        .bind(starts)
        .bind(ends)
        .bind(text.as_bytes())
        .fetch_one(db.pool())
    };
    for (starts, ends) in [(vec![], vec![]), (vec![5], vec![]), (vec![5], vec![6, 7])] {
        assert!(clocks(starts, ends).await.is_err());
    }
    // "ord" of "word", with the "o" typed last.
    let stored = clocks(vec![5, 3], vec![6, 5]).await?;
    assert_eq!(stored, text.as_bytes());
    db.close().await
}
