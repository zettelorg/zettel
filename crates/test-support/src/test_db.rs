//! A throwaway database per test, cloned from the migrated template.

use std::io::{self, Write as _};
use std::net::SocketAddr;
use std::time::Duration;

use anyhow::Context as _;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};
use sqlx::{ConnectOptions as _, Connection as _, PgConnection, PgPool};

use crate::door::Door;
use crate::template::ddl;
use crate::{ADMIN_URL_ENV, DbName, MIGRATOR, TEMPLATE_DB};

/// Connections per test pool. Small on purpose: tests run in parallel against
/// one server, and Postgres' default `max_connections` is 100.
const POOL_SIZE: u32 = 4;

/// How long `Drop` waits. It blocks the test's own runtime, so a connection that was being opened
/// there stays half open, and `DROP DATABASE` waits for it, as does every other test. When the
/// process ends, so does that.
const DROP_LIMIT: Duration = Duration::from_secs(5);

/// A database cloned from [`TEMPLATE_DB`] for one test.
///
/// Clean up with [`TestDb::close`], which is async and reports failures:
///
/// ```no_run
/// # async fn example() -> anyhow::Result<()> {
/// let db = zettel_test_support::TestDb::new().await?;
/// // ... use db.pool() ...
/// db.close().await?;
/// # Ok(())
/// # }
/// ```
///
/// If a test panics (or forgets) before `close`, `Drop` falls back to dropping
/// the database from a separate OS thread with its own small runtime. It never
/// calls into the test's runtime (so it cannot hit tokio's "cannot block
/// inside a runtime" panic), and it only logs failures, since panicking in
/// `Drop` during an unwind would abort. Against the per-run container a
/// leaked database is harmless anyway: the whole container is discarded.
#[derive(Debug)]
pub struct TestDb {
    pool: PgPool,
    name: DbName,
    pub(crate) door: Door,
    /// `Some` until the database has been dropped.
    cleanup: Option<Cleanup>,
}

#[derive(Debug)]
struct Cleanup {
    admin: PgConnectOptions,
    name: DbName,
}

/// A database that a test has filled, and that nobody is connected to any more. A test with many steps, each of which needs
/// the same rows and changes them, fills one and gives each step a copy: that takes a part of the time.
///
/// It is made with [`TestDb::into_original`], and dropped as a [`TestDb`] is.
#[derive(Debug)]
pub struct Original {
    db: TestDb,
    admin: PgConnectOptions,
}

impl Original {
    /// A database with everything that is in this one.
    ///
    /// # Errors
    ///
    /// Fails as [`TestDb::new`] does.
    pub async fn copy(&self) -> anyhow::Result<TestDb> {
        TestDb::copy_of(self.db.name.clone(), "", &self.admin).await
    }

    /// Drops the database.
    ///
    /// # Errors
    ///
    /// Fails if it cannot be dropped.
    pub async fn close(self) -> anyhow::Result<()> {
        self.db.close().await
    }
}

/// The Postgres that all tests share.
fn shared() -> anyhow::Result<PgConnectOptions> {
    let url = std::env::var(ADMIN_URL_ENV).with_context(|| {
        format!(
            "{ADMIN_URL_ENV} is not set. Database tests run under cargo-nextest \
             (`mise run test:rust`), whose setup script starts Postgres and sets it. \
             Plain `cargo test` does not run setup scripts."
        )
    })?;
    url.parse()
        .with_context(|| format!("{ADMIN_URL_ENV} is not a Postgres URL"))
}

impl TestDb {
    /// Clones the template into a new uniquely named database and connects a
    /// pool to it.
    ///
    /// # Errors
    ///
    /// Fails if [`ADMIN_URL_ENV`] is unset (the tests were not started through
    /// nextest's setup script) or the clone cannot be created.
    pub async fn new() -> anyhow::Result<Self> {
        Self::on(&shared()?).await
    }

    /// The same in the Postgres that `admin` leads to. It has the template too.
    pub(crate) async fn on(admin: &PgConnectOptions) -> anyhow::Result<Self> {
        let template = DbName::new(TEMPLATE_DB).context("TEMPLATE_DB is a valid name")?;
        Self::copy_of(template, "", admin).await
    }

    /// A database with every migration, in the locale `C`: there Postgres knows the case of the letters of ASCII
    /// alone, so `lower('É')` is `É`. A server can be given such a database, and a rule that is to hold in every
    /// database is tried in this one as well.
    ///
    /// # Errors
    ///
    /// Fails as [`TestDb::new`] does, and if a migration does.
    pub async fn in_the_locale_c() -> anyhow::Result<Self> {
        let empty = DbName::new("template0").context("a valid name")?;
        let locale = " LC_COLLATE 'C' LC_CTYPE 'C'";
        let db = Self::copy_of(empty, locale, &shared()?).await?;
        MIGRATOR.run(&db.pool).await?;
        Ok(db)
    }

    /// A database as an older version left it: with the migrations up to `version` and no later ones.
    /// `None` is one that no version has seen.
    ///
    /// # Errors
    ///
    /// Fails as [`TestDb::new`] does, and if there is no such migration.
    pub async fn left_at(version: Option<i64>) -> anyhow::Result<Self> {
        // The empty database that every Postgres has.
        let empty = DbName::new("template0").context("a valid name")?;
        let db = Self::copy_of(empty, "", &shared()?).await?;
        if let Some(version) = version {
            anyhow::ensure!(MIGRATOR.version_exists(version), "no migration {version}");
            MIGRATOR.run_to(version, &db.pool).await?;
        }
        Ok(db)
    }

    /// `locale`: what follows the template in the statement, or nothing for the locale of the template.
    async fn copy_of(
        template: DbName,
        locale: &'static str,
        admin: &PgConnectOptions,
    ) -> anyhow::Result<Self> {
        let name = DbName::unique_test_name();

        let mut conn = PgConnection::connect_with(admin)
            .await
            .context("connecting to the admin database")?;
        ddl(
            &mut conn,
            format!("CREATE DATABASE {name} TEMPLATE {template}{locale}"),
        )
        .await?;
        conn.close().await?;

        // From here on a failure must still drop the new database.
        let cleanup = Cleanup {
            admin: admin.clone(),
            name: name.clone(),
        };
        let connected = PgPoolOptions::new()
            .max_connections(POOL_SIZE)
            // A hundred people who come at once share these few, on a machine that is busy with other tests.
            .acquire_timeout(Duration::from_secs(30))
            // Like the connections of the server (`PLANNER` in `crates/db/src/connect.rs`): compiling a query of a few
            // milliseconds takes Postgres several hundred, and more on a machine that is busy with other tests.
            .connect_with(
                admin
                    .clone()
                    .database(name.as_str())
                    .options([("jit", "off")]),
            )
            .await;
        match connected {
            Ok(pool) => Ok(Self {
                pool,
                name,
                door: Door::default(),
                cleanup: Some(cleanup),
            }),
            Err(error) => Err(not_connected(error, cleanup.run().await)),
        }
    }

    /// The pool for this test's database.
    #[must_use]
    pub fn pool(&self) -> &PgPool {
        &self.pool
    }

    /// The database's name.
    #[must_use]
    pub fn name(&self) -> &DbName {
        &self.name
    }

    /// A connection URL for the database, for code that connects by itself.
    #[must_use]
    pub fn url(&self) -> String {
        self.pool.connect_options().to_url_lossy().to_string()
    }

    /// The host and port of Postgres.
    #[must_use]
    pub fn server(&self) -> (String, u16) {
        let options = self.pool.connect_options();
        (options.get_host().to_owned(), options.get_port())
    }

    /// The same as [`TestDb::url`] by way of `address`, where something passes everything on to
    /// [`TestDb::server`].
    #[must_use]
    pub fn url_through(&self, address: SocketAddr) -> String {
        let options = PgConnectOptions::clone(&self.pool.connect_options());
        let options = options.host(&address.ip().to_string()).port(address.port());
        options.to_url_lossy().to_string()
    }

    /// Runs a script of many statements, such as a dump of data. All of it is stored, or nothing. One of
    /// `pg_dump --disable-triggers` needs a superuser.
    ///
    /// # Errors
    ///
    /// Fails if a statement does.
    pub async fn load(&self, script: &'static str) -> anyhow::Result<()> {
        // A connection of its own: a dump changes its settings.
        let mut conn = PgConnection::connect_with(&self.pool.connect_options()).await?;
        sqlx::raw_sql(script).execute(&mut conn).await?;
        conn.close().await?;
        Ok(())
    }

    /// Runs a statement and returns how many rows it changed, for tests in crates that may not use
    /// `sqlx`. Values are bound as text, so write `$1::uuid` for an id.
    ///
    /// # Errors
    ///
    /// Fails if the statement does.
    pub async fn run(&self, sql: &'static str, values: &[&str]) -> anyhow::Result<u64> {
        let mut query = sqlx::query(sql);
        for value in values {
            query = query.bind(*value);
        }
        Ok(query.execute(&self.pool).await?.rows_affected())
    }

    /// Runs a query that returns one text column, for tests in crates that may not use `sqlx`.
    /// Values are bound as in [`TestDb::run`]; write `x::text` for a column that is not text.
    ///
    /// # Errors
    ///
    /// Fails if the query does.
    pub async fn texts(
        &self,
        sql: &'static str,
        values: &[&str],
    ) -> anyhow::Result<Vec<Option<String>>> {
        let mut query = sqlx::query_scalar(sql);
        for value in values {
            query = query.bind(*value);
        }
        Ok(query.fetch_all(&self.pool).await?)
    }

    /// Closes the pool and keeps the database as it is, to be copied. Whatever else is connected to it has to be gone.
    ///
    /// # Errors
    ///
    /// Fails if the test has another Postgres than the others.
    pub async fn into_original(self) -> anyhow::Result<Original> {
        self.pool.close().await;
        let admin = shared()?;
        Ok(Original { db: self, admin })
    }

    /// Closes the pool and drops the database.
    ///
    /// # Errors
    ///
    /// Fails if the database cannot be dropped.
    pub async fn close(mut self) -> anyhow::Result<()> {
        self.pool.close().await;
        match self.cleanup.take() {
            Some(cleanup) => cleanup.run().await,
            None => Ok(()),
        }
    }
}

/// A pool whose server does not exist (nothing listens on port 1), for testing
/// what happens without a database. sqlx retries a refused connection until
/// the acquire timeout, so that is short.
///
/// # Errors
///
/// Fails only if the hard-coded URL does not parse. Must run inside a tokio
/// runtime, like every pool.
pub fn unreachable_pool() -> anyhow::Result<PgPool> {
    PgPoolOptions::new()
        .acquire_timeout(Duration::from_millis(200))
        .connect_lazy("postgres://postgres:postgres@127.0.0.1:1/unreachable")
        .context("parsing the unreachable database URL")
}

/// Why a test got no pool, with what became of the database that was made for it.
fn not_connected(error: sqlx::Error, cleanup: anyhow::Result<()>) -> anyhow::Error {
    let what = "connecting to the cloned test database";
    anyhow::Error::new(error).context(match cleanup {
        Ok(()) => what.to_owned(),
        Err(left) => format!("{what}, which could not be dropped either ({left:#})"),
    })
}

impl Cleanup {
    /// `WITH (FORCE)` terminates any connection still open on the database
    /// (Postgres 13+), so a pool that was not closed cannot block the drop.
    async fn run(self) -> anyhow::Result<()> {
        let mut conn = PgConnection::connect_with(&self.admin)
            .await
            .context("connecting to the admin database")?;
        ddl(
            &mut conn,
            format!("DROP DATABASE IF EXISTS {} WITH (FORCE)", self.name),
        )
        .await?;
        conn.close().await?;
        Ok(())
    }

    /// The `Drop` path: run the async cleanup on a fresh thread and runtime.
    fn run_detached_from_runtime(self) -> anyhow::Result<()> {
        let thread = std::thread::spawn(move || {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .context("building the cleanup runtime")?
                .block_on(async {
                    let run = tokio::time::timeout(DROP_LIMIT, self.run());
                    run.await
                        .context("Postgres is still waiting for this test to end")?
                })
        });
        match thread.join() {
            Ok(result) => result,
            Err(_panic) => Err(anyhow::anyhow!("the cleanup thread panicked")),
        }
    }
}

impl Drop for TestDb {
    fn drop(&mut self) {
        let Some(cleanup) = self.cleanup.take() else {
            return;
        };
        let name = cleanup.name.clone();
        if let Err(error) = cleanup.run_detached_from_runtime() {
            let _ = writeln!(
                io::stderr(),
                "TestDb: could not drop test database {name}: {error:#}"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_clean_up_does_not_hide_why_the_test_could_not_start() {
        let timeout = || sqlx::Error::PoolTimedOut;
        let clean = not_connected(timeout(), Ok(()));
        let left = not_connected(timeout(), Err(anyhow::anyhow!("no such role")));
        for error in [&clean, &left] {
            assert!(matches!(
                error.downcast_ref::<sqlx::Error>(),
                Some(sqlx::Error::PoolTimedOut)
            ));
        }
        assert!(!format!("{clean:#}").contains("dropped"), "{clean:#}");
        let left = format!("{left:#}");
        assert!(left.contains("could not be dropped"), "{left}");
        assert!(left.contains("no such role"), "{left}");
    }
}
