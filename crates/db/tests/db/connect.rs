//! What the server does when it starts.

use anyhow::{Context as _, Result};
use zettel_db::{SetupState, connect_and_migrate};
use zettel_test_support::TestDb;

#[tokio::test]
async fn an_empty_database_is_brought_up_to_date() -> Result<()> {
    let test_db = TestDb::new().await?;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(test_db.pool())
        .await?;
    let db = connect_and_migrate(&test_db.url()).await?;
    assert_eq!(db.setup_state().await?, SetupState::Unclaimed);
    db.close().await;
    // The second start has nothing to do.
    let again = connect_and_migrate(&test_db.url()).await?;
    again.ping().await?;
    again.close().await;
    test_db.close().await
}

#[tokio::test]
async fn a_url_that_is_none_is_not_repeated() -> Result<()> {
    let error = connect_and_migrate("postgres://zettel:hunter2@[bad/zettel")
        .await
        .err()
        .context("it connected")?;
    let shown = format!("{error:#} {error:?}");
    assert!(shown.contains("DATABASE_URL"), "{shown}");
    assert!(!shown.contains("hunter2"), "{shown}");
    Ok(())
}
