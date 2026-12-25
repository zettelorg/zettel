//! Every query against a real Postgres, and how its failures are classified.
//! Each test has its own database, cloned from the migrated template.

use anyhow::{Result, bail};
use zettel_api::ItemName;
use zettel_db::{Constraint, Db, DbError, items};
use zettel_test_support::{TestDb, unreachable_pool};

fn handle(db: &TestDb) -> Db {
    Db::from_pool(db.pool().clone())
}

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
async fn created_items_are_listed_oldest_first() -> Result<()> {
    let db = TestDb::new().await?;
    let handle = handle(&db);
    assert_eq!(items::list(&handle).await?, []);

    let first = items::create(&handle, &ItemName::try_from("b".to_owned())?).await?;
    let second = items::create(&handle, &ItemName::try_from("a".to_owned())?).await?;
    assert_eq!(first.name.as_str(), "b");
    assert_ne!(first.id, second.id);
    assert_eq!(items::list(&handle).await?, [first, second]);
    db.close().await
}

#[tokio::test]
async fn an_unreachable_database_is_unavailable() -> Result<()> {
    let handle = Db::from_pool(unreachable_pool()?);
    let ping = handle.ping().await;
    assert!(matches!(ping, Err(DbError::Unavailable(_))), "{ping:?}");
    let listed = items::list(&handle).await;
    assert!(matches!(listed, Err(DbError::Unavailable(_))), "{listed:?}");
    Ok(())
}

#[tokio::test]
async fn a_known_constraint_is_reported_with_its_fixed_message() -> Result<()> {
    let db = TestDb::new().await?;
    let error = failure_of(&db, "INSERT INTO items (name) VALUES ('  secret  ')").await?;
    assert_eq!(error.to_string(), Constraint::ItemName.message());
    let DbError::Constraint { constraint, cause } = error else {
        bail!("expected a constraint violation, got {error:?}");
    };
    assert_eq!(constraint, Constraint::ItemName);
    // The cause says what Postgres rejected, but not the row it rejected.
    let cause = cause.to_string();
    assert!(cause.contains("items_name_check"), "{cause}");
    assert!(!cause.contains("secret"), "{cause}");
    db.close().await
}

/// Postgres names check and foreign-key constraints per table, so another
/// table may reuse a listed name.
#[tokio::test]
async fn a_listed_constraint_name_on_another_table_is_internal() -> Result<()> {
    let db = TestDb::new().await?;
    sqlx::query("CREATE TABLE other (n INT CONSTRAINT items_name_check CHECK (n > 0))")
        .execute(db.pool())
        .await?;
    let error = failure_of(&db, "INSERT INTO other (n) VALUES (0)").await?;
    assert!(matches!(error, DbError::Internal(_)), "{error:?}");
    db.close().await
}

#[tokio::test]
async fn an_unlisted_constraint_is_internal() -> Result<()> {
    let db = TestDb::new().await?;
    items::create(&handle(&db), &ItemName::try_from("x".to_owned())?).await?;
    // Violates the primary key, which no client input can.
    let error = failure_of(
        &db,
        "INSERT INTO items (id, name) SELECT id, name FROM items",
    )
    .await?;
    assert!(matches!(error, DbError::Internal(_)), "{error:?}");
    assert_eq!(error.to_string(), "database operation failed");
    db.close().await
}

#[tokio::test]
async fn a_stored_name_that_breaks_the_rules_is_internal() -> Result<()> {
    let db = TestDb::new().await?;
    for sql in [
        "ALTER TABLE items DROP CONSTRAINT items_name_check",
        "INSERT INTO items (name) VALUES ('')",
    ] {
        sqlx::query(sql).execute(db.pool()).await?;
    }
    let listed = items::list(&handle(&db)).await;
    assert!(matches!(listed, Err(DbError::Internal(_))), "{listed:?}");
    db.close().await
}
