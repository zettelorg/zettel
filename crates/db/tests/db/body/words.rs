//! Words and numbers that stand in the schema as well as in the code.

use anyhow::Result;
use zettel_api::VersionCause;
use zettel_db::body::{Damage, PROJECTOR_VERSION};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{BodyWorld, PageWorld, World};

/// The words in the check of a column, which is written as `ARRAY['a'::text, 'b'::text]`.
async fn allowed(db: &TestDb, check: &str) -> Result<Vec<String>> {
    let found = sqlx::query_scalar(
        "SELECT word[1] FROM pg_constraint, regexp_matches(pg_get_constraintdef(oid), '''(\\w+)''', 'g') word
          WHERE conname = $1",
    );
    Ok(found.bind(check).fetch_all(db.pool()).await?)
}

#[tokio::test]
async fn the_schema_knows_the_words_of_the_code() -> Result<()> {
    let db = TestDb::new().await?;
    let damages = Damage::ALL.map(Damage::as_str);
    assert_eq!(allowed(&db, "page_doc_damage_check").await?, damages);
    let causes = VersionCause::ALL.iter().map(|cause| cause.as_str());
    let causes: Vec<_> = causes.collect();
    assert_eq!(allowed(&db, "page_revision_cause_check").await?, causes);
    db.close().await
}

/// Or every page of the fixtures would be projected again as soon as a server starts.
#[tokio::test]
async fn the_fixtures_are_projected_by_this_version() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    BodyWorld::create(&db, &world.a, &pages).await?;
    let versions: Vec<i16> =
        sqlx::query_scalar("SELECT DISTINCT projector_version FROM page_projection")
            .fetch_all(db.pool())
            .await?;
    assert_eq!(versions, [PROJECTOR_VERSION]);
    db.close().await
}
