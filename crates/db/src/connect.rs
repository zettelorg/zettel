//! Connecting, and bringing the schema up to date.

use std::time::Duration;

use anyhow::{Context as _, ensure};
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{PgConnection, PgPool};

use crate::Db;

/// The SQL migrations in the workspace's top-level `migrations/`, embedded at
/// compile time. The test harness (`zettel-test-support`) applies the same
/// folder to its template database.
static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// The oldest Postgres the SQL here runs on, as `server_version_num` writes it.
const OLDEST_SERVER: i32 = 180_000;

const POOL_SIZE: u32 = 20;

/// Fail requests fast while the database is down instead of queueing them
/// behind sqlx's 30 s default.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// Limits on every connection that serves requests: nothing waits forever, and
/// a forgotten transaction does not keep its locks.
const LIMITS: [(&str, &str); 3] = [
    ("statement_timeout", "30s"),
    ("lock_timeout", "5s"),
    ("idle_in_transaction_session_timeout", "60s"),
];

/// Connects to `database_url` and applies every pending migration.
///
/// # Errors
///
/// Fails if the database is unreachable or older than Postgres 18, or if a
/// migration fails.
pub async fn connect_and_migrate(database_url: &str) -> anyhow::Result<Db> {
    let options: PgConnectOptions = database_url
        .parse()
        .context("DATABASE_URL is not a Postgres URL")?;
    // On a connection without the limits: a migration may take long.
    let one = connect(options.clone(), 1).await?;
    migrate(&one).await?;
    one.close().await;
    Ok(Db::from_pool(
        connect(options.options(LIMITS), POOL_SIZE).await?,
    ))
}

async fn connect(options: PgConnectOptions, connections: u32) -> anyhow::Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(connections)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .connect_with(options)
        .await
        .context("connecting to DATABASE_URL")
}

async fn migrate(pool: &PgPool) -> anyhow::Result<()> {
    let mut conn = pool.acquire().await.context("connecting to DATABASE_URL")?;
    refuse_old_server(&mut conn).await?;
    MIGRATOR
        .run(&mut *conn)
        .await
        .context("applying migrations")
}

async fn refuse_old_server(conn: &mut PgConnection) -> anyhow::Result<()> {
    let version: i32 = sqlx::query_scalar("SELECT current_setting('server_version_num')::int")
        .fetch_one(conn)
        .await
        .context("asking Postgres for its version")?;
    require_version(version)
}

fn require_version(version: i32) -> anyhow::Result<()> {
    ensure!(
        version >= OLDEST_SERVER,
        "Zettel needs Postgres {} or newer, and this server is version {}",
        OLDEST_SERVER / 10_000,
        version / 10_000
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use zettel_api::WorkspaceId;
    use zettel_test_support::TestDb;

    use super::*;
    use crate::DbError;

    #[tokio::test]
    async fn waiting_for_a_lock_ends_as_unavailable() -> anyhow::Result<()> {
        let test_db = TestDb::new().await?;
        let db = connect_and_migrate(&test_db.url()).await?;
        for (name, limit) in LIMITS {
            let set: String = sqlx::query_scalar("SELECT current_setting($1)")
                .bind(name)
                .fetch_one(&db.pool)
                .await?;
            assert_eq!(set.replace("1min", "60s"), limit, "{name}");
        }

        let id = WorkspaceId::generate();
        sqlx::query("INSERT INTO workspaces (id, name, slug) VALUES ($1, 'A', 'a')")
            .bind(id.0)
            .execute(&db.pool)
            .await?;
        let held = db.write_as_invitee(id).await?;
        let waited = db.write_as_invitee(id).await;
        assert!(matches!(waited, Err(DbError::Unavailable(_))), "{waited:?}");
        drop(held);
        db.close().await;
        test_db.close().await
    }

    /// The tests would prove little on a newer version than the oldest one that is let in.
    #[test]
    fn the_tests_run_on_the_oldest_server_that_is_accepted() {
        let tag = zettel_test_support::container::POSTGRES_TAG;
        let major: i32 = tag.split(['-', '.']).next().unwrap().parse().unwrap();
        assert_eq!(major * 10_000, OLDEST_SERVER);
    }

    #[test]
    fn a_server_older_than_18_is_refused() {
        assert!(require_version(180_000).is_ok());
        assert!(require_version(190_001).is_ok());
        let error = require_version(170_009).unwrap_err().to_string();
        assert!(error.contains("version 17"), "{error}");
    }
}
