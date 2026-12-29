//! What the server does when it starts.

use anyhow::{Context as _, Result};
use zettel_db::body::migrate;
use zettel_db::{SecretHash, SetupState, Walk, connect_to_change, connect_to_inspect};
use zettel_test_support::TestDb;

#[tokio::test]
async fn an_empty_database_is_brought_up_to_date() -> Result<()> {
    let test_db = TestDb::new().await?;
    sqlx::raw_sql("DROP SCHEMA public CASCADE; CREATE SCHEMA public")
        .execute(test_db.pool())
        .await?;
    migrate(&test_db.url()).await?;
    let db = connect_to_change(&test_db.url()).await?;
    assert_eq!(db.setup_state().await?, SetupState::Unclaimed);
    db.close().await;
    // The second time there is nothing to do.
    migrate(&test_db.url()).await?;
    let again = connect_to_change(&test_db.url()).await?;
    again.ping().await?;
    again.close().await;
    test_db.close().await
}

#[tokio::test]
async fn a_url_that_is_none_is_not_repeated() -> Result<()> {
    let error = migrate("postgres://zettel:hunter2@[bad/zettel")
        .await
        .err()
        .context("it connected")?;
    let shown = format!("{error:#} {error:?}");
    assert!(shown.contains("DATABASE_URL"), "{shown}");
    assert!(!shown.contains("hunter2"), "{shown}");
    Ok(())
}

/// A backup is looked at as it is, and a server that is running is not disturbed.
#[tokio::test]
async fn whoever_only_looks_can_change_nothing() -> Result<()> {
    let test_db = TestDb::new().await?;
    let db = connect_to_inspect(&test_db.url()).await?;
    assert_eq!(db.totals(Walk::through_all()).await?.pages, 0);
    let token = SecretHash::of(&setup_token()?);
    let written = db.replace_setup_token(&token).await;
    let refused = written.err().context("it could write")?;
    let refused = format!("{:?}", anyhow::Error::from(refused));
    assert!(refused.contains("read-only transaction"), "{refused}");
    db.close().await;
    test_db.close().await
}

fn setup_token() -> Result<zettel_api::SetupToken> {
    Ok("ab".repeat(32).try_into()?)
}

#[tokio::test]
async fn a_database_of_another_version_is_not_looked_at_and_the_reason_says_what_to_do()
-> Result<()> {
    for (change, why) in [
        (
            "DELETE FROM _sqlx_migrations WHERE version = (SELECT max(version) FROM _sqlx_migrations)",
            "of an older version of Zettel",
        ),
        (
            "INSERT INTO _sqlx_migrations SELECT 99990101000000, description, now(), TRUE, '\\x00', 0
               FROM _sqlx_migrations LIMIT 1",
            "of a newer version of Zettel",
        ),
        ("DROP SCHEMA public CASCADE", "nothing of Zettel in this database"),
    ] {
        let test_db = TestDb::new().await?;
        test_db.run(change, &[]).await?;
        let refused = connect_to_inspect(&test_db.url()).await;
        let refused = refused.err().context("it connected")?.to_string();
        assert!(refused.contains(why), "{refused}");
        test_db.close().await?;
    }
    Ok(())
}
