//! How failures of a real Postgres are classified. Each test has its own database, cloned from the
//! migrated template.

use anyhow::{Result, bail};
use zettel_api::InstanceRole;
use zettel_db::{Constraint, Db, DbError};
use zettel_test_support::fixtures::Actor;
use zettel_test_support::{TestDb, unreachable_pool};

use crate::support::{handle, session};

/// Runs `sql` against `db` and classifies its failure.
async fn failure_of(db: &TestDb, sql: &'static str) -> Result<DbError> {
    match sqlx::query(sql).execute(db.pool()).await {
        Ok(_) => bail!("expected `{sql}` to fail"),
        Err(error) => Ok(error.into()),
    }
}

#[tokio::test]
async fn ping_answers() -> Result<()> {
    let db = TestDb::new().await?;
    handle(&db).ping().await?;
    db.close().await
}

#[tokio::test]
async fn an_unreachable_database_is_unavailable() -> Result<()> {
    let handle = Db::from_pool(unreachable_pool()?);
    let ping = handle.ping().await;
    assert!(matches!(ping, Err(DbError::Unavailable(_))), "{ping:?}");
    let state = handle.setup_state().await;
    assert!(matches!(state, Err(DbError::Unavailable(_))), "{state:?}");
    Ok(())
}

#[tokio::test]
async fn a_known_constraint_is_reported_with_its_fixed_message() -> Result<()> {
    let db = TestDb::new().await?;
    let error = failure_of(
        &db,
        "INSERT INTO workspaces (id, name, slug)
         VALUES (uuidv7(), 'One', 'secret'), (uuidv7(), 'Two', 'secret')",
    )
    .await?;
    assert_eq!(error.to_string(), Constraint::SlugTaken.message());
    let DbError::Constraint { constraint, cause } = error else {
        bail!("expected a constraint violation, got {error:?}");
    };
    assert_eq!(constraint, Constraint::SlugTaken);
    // The cause says what Postgres rejected, but not the row it rejected.
    let cause = cause.to_string();
    assert!(cause.contains("workspaces_slug_key"), "{cause}");
    assert!(!cause.contains("secret"), "{cause}");
    db.close().await
}

/// What a query gets when Postgres restarts under it: an answer from the server, and still a reason
/// to try again later.
#[tokio::test]
async fn a_server_that_goes_away_is_unavailable() -> Result<()> {
    let db = TestDb::new().await?;
    let gone = failure_of(&db, "SELECT pg_terminate_backend(pg_backend_pid())").await?;
    assert!(matches!(gone, DbError::Unavailable(_)), "{gone:?}");
    for raise in [
        "DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '57P02'; END $$",
        "DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '57P03'; END $$",
        "DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '08006'; END $$",
    ] {
        let error = failure_of(&db, raise).await?;
        assert!(
            matches!(error, DbError::Unavailable(_)),
            "{raise}: {error:?}"
        );
    }
    let bug = failure_of(&db, "SELECT nothing").await?;
    assert!(matches!(bug, DbError::Internal(_)), "{bug:?}");
    db.close().await
}

/// Postgres names check and foreign-key constraints per table, so another
/// table may reuse a listed name.
#[tokio::test]
async fn a_listed_constraint_name_on_another_table_is_internal() -> Result<()> {
    let db = TestDb::new().await?;
    sqlx::query("CREATE TABLE other (n INT CONSTRAINT group_members_group_fkey CHECK (n > 0))")
        .execute(db.pool())
        .await?;
    let error = failure_of(&db, "INSERT INTO other (n) VALUES (0)").await?;
    assert!(matches!(error, DbError::Internal(_)), "{error:?}");
    db.close().await
}

#[tokio::test]
async fn an_unlisted_constraint_is_internal() -> Result<()> {
    let db = TestDb::new().await?;
    // The wire type refuses a blank name first, so only a bug can get here.
    let error = failure_of(
        &db,
        "INSERT INTO workspaces (id, name, slug) VALUES (uuidv7(), ' ', 'a')",
    )
    .await?;
    assert!(matches!(error, DbError::Internal(_)), "{error:?}");
    assert_eq!(error.to_string(), "database operation failed");
    db.close().await
}

#[tokio::test]
async fn a_stored_name_that_breaks_the_rules_is_internal() -> Result<()> {
    let db = TestDb::new().await?;
    let ana = Actor::create(db.pool(), "Ana", InstanceRole::User).await?;
    for sql in [
        "ALTER TABLE users DROP CONSTRAINT users_display_name_check",
        "UPDATE users SET display_name = ''",
    ] {
        sqlx::query(sql).execute(db.pool()).await?;
    }
    let handle = handle(&db);
    let Some(principal) = session(&handle, &ana).await? else {
        bail!("Ana is not signed in");
    };
    let me = handle.me(&principal).await;
    assert!(matches!(me, Err(DbError::Internal(_))), "{me:?}");
    db.close().await
}
