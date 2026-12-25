//! Everything that talks to Postgres. This is the only application crate that
//! uses `sqlx`: the rest of the workspace holds a [`Db`] and handles a
//! [`DbError`], and never sees a pool, a connection or a `sqlx` error.
//!
//! Queries use sqlx's runtime API (`query_as`), not the compile-time-checked
//! `query!` macros, so building never needs a live database or an offline
//! query cache. The tests in `tests/` are what check the SQL.

mod error;
pub mod items;

pub use error::{Constraint, DbError};

use std::time::Duration;

use anyhow::Context as _;
use sqlx::PgPool;
use sqlx::migrate::Migrator;
use sqlx::postgres::PgPoolOptions;

/// The SQL migrations in the workspace's top-level `migrations/`, embedded at
/// compile time. The test harness (`zettel-test-support`) applies the same
/// folder to its template database.
static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// A handle to the database. Cheap to clone: the pool inside is an `Arc`.
#[derive(Debug, Clone)]
pub struct Db {
    pool: PgPool,
}

impl Db {
    /// Wraps an already-connected (or lazily connecting) pool. It applies no
    /// migrations; the test harness, whose databases are migrated clones, is
    /// the intended caller. The server uses [`connect_and_migrate`].
    #[must_use]
    pub fn from_pool(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Asks the database to answer a trivial query. It can take as long as
    /// acquiring a connection does, so callers that need a bound add one.
    ///
    /// # Errors
    ///
    /// Fails if no connection can be acquired or the query fails.
    pub async fn ping(&self) -> Result<(), DbError> {
        sqlx::query("SELECT 1").execute(&self.pool).await?;
        Ok(())
    }
}

/// Connects to `database_url` and applies every pending migration.
///
/// # Errors
///
/// Fails if the database is unreachable or a migration fails.
pub async fn connect_and_migrate(database_url: &str) -> anyhow::Result<Db> {
    let pool = PgPoolOptions::new()
        // Fail requests fast while the database is down instead of queueing
        // them behind sqlx's 30 s default.
        .acquire_timeout(Duration::from_secs(5))
        .connect(database_url)
        .await
        .context("connecting to DATABASE_URL")?;
    MIGRATOR.run(&pool).await.context("applying migrations")?;
    Ok(Db { pool })
}
