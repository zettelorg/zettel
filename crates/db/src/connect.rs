//! Connecting, and bringing the schema up to date.

use std::time::Duration;

use anyhow::{Context as _, anyhow, bail, ensure};
use sqlx::migrate::Migrator;
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{Connection as _, PgConnection, PgPool};

use crate::Db;

/// The SQL migrations in the workspace's top-level `migrations/`, embedded at
/// compile time. The test harness (`zettel-test-support`) applies the same
/// folder to its template database.
static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// The oldest Postgres the SQL here runs on, as `server_version_num` writes it.
const OLDEST_SERVER: i32 = 180_000;

const POOL_SIZE: u32 = 20;

/// For bodies: four that save, one that tries again, and three that settle.
const BODY_POOL_SIZE: u32 = 8;

/// Fail requests fast while the database is down instead of queueing them
/// behind sqlx's 30 s default.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest a statement may run, `COMMIT` included.
pub(crate) const STATEMENT_LIMIT: Duration = Duration::from_secs(30);

/// Limits on every connection that serves requests: nothing waits forever, and
/// a forgotten transaction does not keep its locks.
const LIMITS: [(&str, Duration); 3] = [
    ("statement_timeout", STATEMENT_LIMIT),
    ("lock_timeout", Duration::from_secs(5)),
    (
        "idle_in_transaction_session_timeout",
        Duration::from_secs(60),
    ),
];

/// Where bodies are written. Whoever writes one locks the page's row, and others go on without it, so nobody
/// waits long for such a lock.
const BODY_LOCK_LIMIT: (&str, &str) = ("lock_timeout", "1s");

/// Connects to `database_url` and applies every pending migration.
///
/// This is for `zettel migrate`. It takes no part in who may write bodies: see [`start`](crate::body::start) for the
/// server.
///
/// # Errors
///
/// Fails if the database is unreachable or older than Postgres 18, or if a
/// migration fails.
pub async fn connect_and_migrate(database_url: &str) -> anyhow::Result<Db> {
    let options = read_url(database_url)?;
    let mut one = connect_first(database_url, &options).await?;
    migrate(&mut one).await?;
    one.close().await.context("closing a connection")?;
    connect_pools(options).await
}

/// Connects to change accounts, beside a running server or without one. It applies no migration: an older server
/// may be running, and would find tables that it does not know.
///
/// # Errors
///
/// Fails if the database is unreachable or older than Postgres 18, or if its tables are not those of this
/// version of Zettel.
pub async fn connect_to_change(database_url: &str) -> anyhow::Result<Db> {
    let options = read_url(database_url)?;
    require_this_version(database_url, &options).await?;
    connect_pools(options).await
}

/// How many connections a program has that only looks.
const INSPECTING: u32 = 6;

/// Connects to look at what is stored, on connections that cannot change anything. It applies no migration: a
/// restored backup is looked at as it is, and a database that a server is using stays as that one needs it.
///
/// # Errors
///
/// Fails if the database is unreachable or older than Postgres 18, or if its tables are not those of this
/// version of Zettel.
pub async fn connect_to_inspect(database_url: &str) -> anyhow::Result<Db> {
    let options = read_url(database_url)?.options([("default_transaction_read_only", "on")]);
    require_this_version(database_url, &options).await?;
    let options = limited(options).options([
        // Reading a large table once takes minutes. Reading a page has a limit of its own.
        ("statement_timeout", "0"),
        // To find one row in a small table Postgres likes to read all of it, and would then fail for every row if
        // one block cannot be read.
        ("enable_seqscan", "off"),
    ]);
    Ok(Db::from_pool(connect(options, INSPECTING).await?))
}

async fn require_this_version(
    database_url: &str,
    options: &PgConnectOptions,
) -> anyhow::Result<()> {
    let mut one = connect_first(database_url, options).await?;
    refuse_old_server(&mut one).await?;
    refuse_other_tables(&mut one).await?;
    one.close().await.context("closing a connection")
}

async fn refuse_other_tables(conn: &mut PgConnection) -> anyhow::Result<()> {
    let has_any: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(&mut *conn)
        .await
        .context("looking for the tables of Zettel")?;
    ensure!(
        has_any,
        "there is nothing of Zettel in this database. Is it the right one, and was the backup restored into it?"
    );
    let applied: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations WHERE success")
            .fetch_all(conn)
            .await
            .context("asking which version of Zettel the database is of")?;
    let ours = MIGRATOR.iter();
    let ours: Vec<(i64, Vec<u8>)> = ours
        .map(|one| (one.version, one.checksum.to_vec()))
        .collect();
    ensure!(
        applied.iter().all(|one| ours.contains(one)),
        "this database is of a newer version of Zettel than this program. Use the `zettel` of that version"
    );
    ensure!(
        applied.len() == ours.len(),
        "this database is of an older version of Zettel. If a server of that version is still running, use its own \
         `zettel`. If none is, `zettel migrate` brings the database up to date, as the start of a server does"
    );
    Ok(())
}

/// `COMMIT` is answered when it is on the disk, and not before.
pub(crate) const DURABLE: (&str, &str) = ("synchronous_commit", "on");

/// What to try if the address looks as if it ends in the middle of the password.
const SPECIAL: &str =
    "If the password has a /, ? or # in it, write %2F, %3F or %23 instead: the address ends there";

/// Whether there is an `@` after the part of the address that has the host. Then what looks like the host and the
/// port may be the user and the beginning of the password, and must not be shown.
fn may_be_cut(database_url: &str) -> bool {
    let address = database_url.split_once("://").map(|(_, rest)| rest);
    let rest = address.and_then(|rest| rest.split_once(['/', '?', '#']));
    rest.is_some_and(|(_, rest)| rest.contains('@'))
}

/// The settings that every connection has. The driver takes a URL with any scheme, and would look for Postgres
/// where a MySQL is.
pub(crate) fn read_url(database_url: &str) -> anyhow::Result<PgConnectOptions> {
    let is_postgres = ["postgres://", "postgresql://"]
        .iter()
        .any(|scheme| database_url.starts_with(scheme));
    ensure!(is_postgres, "DATABASE_URL is not a Postgres URL");
    let options: PgConnectOptions = match database_url.parse() {
        Ok(options) => options,
        // The reason would be a port that nobody has written.
        Err(_) if may_be_cut(database_url) => {
            bail!("DATABASE_URL is not a Postgres URL. {SPECIAL}")
        }
        Err(error) => {
            return Err(anyhow::Error::from(error).context("DATABASE_URL is not a Postgres URL"));
        }
    };
    let needs_tls = matches!(
        options.get_ssl_mode(),
        PgSslMode::Require | PgSslMode::VerifyCa | PgSslMode::VerifyFull
    );
    ensure!(
        !needs_tls,
        "sslmode in DATABASE_URL, or PGSSLMODE, asks for TLS, and Zettel can speak to Postgres only without it. If \
         you trust the network in between, take it out or set it to disable"
    );
    Ok(options.options([
        // The planner expects far more access lists than there are, and Postgres then compiles queries that
        // take a few milliseconds. The compiling takes several hundred.
        ("jit", "off"),
        // Even if the owner of the database has turned it off to have it faster: people are told "Saved",
        // and which server may write has to be known after a crash as well.
        DURABLE,
    ]))
}

/// A connection of no pool and without the limits: a migration may take long. While Postgres starts, this
/// tries for as long as a pool does.
pub(crate) async fn connect_one(options: PgConnectOptions) -> anyhow::Result<PgConnection> {
    let pool = connect(options, 1).await?;
    let conn = pool.acquire().await.context("connecting to DATABASE_URL")?;
    Ok(conn.detach())
}

/// How long the last try may take that finds out why there is no connection.
const LAST_TRY: Duration = Duration::from_secs(1);

/// The first connection of a program, whose failure somebody reads who has just written the settings. A pool only
/// says that its time was up, whatever it ran into, so this looks once more.
pub(crate) async fn connect_first(
    database_url: &str,
    options: &PgConnectOptions,
) -> anyhow::Result<PgConnection> {
    let error = match connect_one(options.clone()).await {
        Ok(conn) => return Ok(conn),
        Err(error) => error,
    };
    if !matches!(error.downcast_ref(), Some(sqlx::Error::PoolTimedOut)) {
        return Err(error);
    }
    let silent = nothing_answers(database_url, options);
    match tokio::time::timeout(LAST_TRY, PgConnection::connect_with(options)).await {
        Ok(Ok(conn)) => Ok(conn),
        Ok(Err(error @ sqlx::Error::Io(_))) => Err(anyhow::Error::from(error).context(silent)),
        // It does answer: it is still starting, or has no connection left.
        Ok(Err(error)) => Err(anyhow::Error::from(error).context("connecting to DATABASE_URL")),
        Err(_elapsed) => Err(anyhow!(silent)),
    }
}

fn nothing_answers(database_url: &str, options: &PgConnectOptions) -> String {
    if may_be_cut(database_url) {
        return format!("nothing answers where DATABASE_URL leads. {SPECIAL}");
    }
    format!(
        "nothing answers at {}:{}, where DATABASE_URL leads. Is Postgres running there, and can this machine reach it?",
        options.get_host(),
        options.get_port()
    )
}

fn limited(options: PgConnectOptions) -> PgConnectOptions {
    options.options(LIMITS.map(|(name, limit)| (name, format!("{}ms", limit.as_millis()))))
}

/// The connections that a server works with.
pub(crate) async fn connect_pools(options: PgConnectOptions) -> anyhow::Result<Db> {
    let options = limited(options);
    let for_bodies = options.clone().options([BODY_LOCK_LIMIT]);
    Ok(Db::from_pools(
        connect(options, POOL_SIZE).await?,
        connect(for_bodies, BODY_POOL_SIZE).await?,
    ))
}

/// How long a connection has to answer when it is given back.
pub(crate) const SIGN_OF_LIFE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

/// The same when somebody waits for it. Less than [`ACQUIRE_TIMEOUT`], so that after a break of the network
/// the next one is tried, and not each dead connection makes one request or one save fail.
const SIGN_OF_LIFE_NOW: Duration = Duration::from_secs(1);

/// Asks a connection for a sign of life. sqlx does so too, but waits for as long as it takes, and a
/// connection whose other end went silent would be missing from the pool until the operating system gives
/// up on it, many minutes later. An error makes the pool close it.
async fn is_alive(conn: &mut PgConnection, limit: Duration) -> Result<bool, sqlx::Error> {
    match tokio::time::timeout(limit, conn.ping()).await {
        Ok(answer) => answer.map(|()| true),
        Err(elapsed) => Err(sqlx::Error::Io(elapsed.into())),
    }
}

pub(crate) async fn connect(options: PgConnectOptions, connections: u32) -> anyhow::Result<PgPool> {
    PgPoolOptions::new()
        .max_connections(connections)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .test_before_acquire(false)
        .before_acquire(|conn, _| Box::pin(is_alive(conn, SIGN_OF_LIFE_NOW)))
        .after_release(|conn, _| Box::pin(is_alive(conn, SIGN_OF_LIFE)))
        .connect_with(options)
        .await
        .context("connecting to DATABASE_URL")
}

pub(crate) async fn migrate(conn: &mut PgConnection) -> anyhow::Result<()> {
    refuse_old_server(conn).await?;
    // Otherwise Postgres says at each start that a table is there already, and the log has it.
    sqlx::query("SET client_min_messages = warning")
        .execute(&mut *conn)
        .await
        .context("asking Postgres to say less")?;
    MIGRATOR.run(conn).await.context("applying migrations")
}

pub(crate) async fn refuse_old_server(conn: &mut PgConnection) -> anyhow::Result<()> {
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
    use tokio::io::AsyncWriteExt as _;
    use zettel_api::WorkspaceId;
    use zettel_test_support::TestDb;

    use super::*;
    use crate::DbError;

    #[tokio::test]
    async fn waiting_for_a_lock_ends_as_unavailable() -> anyhow::Result<()> {
        let test_db = TestDb::new().await?;
        let db = connect_and_migrate(&test_db.url()).await?;
        for (name, limit) in LIMITS {
            let set: String = sqlx::query_scalar("SELECT setting FROM pg_settings WHERE name = $1")
                .bind(name)
                .fetch_one(&db.pool)
                .await?;
            assert_eq!(
                set,
                limit.as_millis().to_string(),
                "{name}, in milliseconds"
            );
        }

        let jit: String = sqlx::query_scalar("SHOW jit").fetch_one(&db.pool).await?;
        assert_eq!(jit, "off");
        // The database of the tests has it off.
        for (name, set) in [
            ("synchronous_commit", "on"),
            ("lock_timeout", "1000"),
            ("statement_timeout", "30000"),
            ("jit", "off"),
        ] {
            let found: String =
                sqlx::query_scalar("SELECT setting FROM pg_settings WHERE name = $1")
                    .bind(name)
                    .fetch_one(&db.body_pool)
                    .await?;
            assert_eq!(found, set, "{name}, where bodies are written");
        }

        let id = WorkspaceId::generate();
        sqlx::query("INSERT INTO workspaces (id, name, slug) VALUES ($1, 'A', 'a')")
            .bind(id.0)
            .execute(&db.pool)
            .await?;
        // By someone outside this process, so that it is Postgres that makes it wait.
        let mut held = test_db.pool().begin().await?;
        sqlx::query("SELECT 1 FROM workspaces FOR UPDATE")
            .execute(&mut *held)
            .await?;
        let waited = db.write_as_invitee(id, crate::once::Unnamed::Machine).await;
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
    fn a_url_of_another_database_is_refused_without_repeating_it() {
        for good in ["postgres://zettel@db/zettel", "postgresql://db"] {
            assert!(read_url(good).is_ok(), "{good}");
        }
        for bad in [
            "mysql://a:hunter2@db/a",
            "db",
            "postgres://a:hunter2@db:x/a",
        ] {
            let error = format!("{:#}", read_url(bad).unwrap_err());
            assert!(error.contains("DATABASE_URL"), "{error}");
            assert!(!error.contains("hunter2"), "{error}");
        }
    }

    #[test]
    fn a_password_that_ends_the_address_is_explained_and_not_shown() {
        for cut in ["/", "?", "#"] {
            let error = read_url(&format!("postgres://a:hunter{cut}2@db/a")).unwrap_err();
            let error = format!("{error:#}");
            assert!(
                error.contains("%23") && !error.contains("hunter"),
                "{error}"
            );
            // Its beginning looks like a port.
            let url = format!("postgres://a:4711{cut}2@db/a");
            let error = nothing_answers(&url, &read_url(&url).unwrap());
            assert!(error.contains("%23") && !error.contains("4711"), "{error}");
        }
        let url = "postgres://a:hunter2@db:4711/a";
        let error = nothing_answers(url, &read_url(url).unwrap());
        assert!(
            error.contains(" db:4711,") && !error.contains("hunter2"),
            "{error}"
        );
    }

    /// Somebody who listens like Postgres, and has only this answer.
    async fn refusal_of_one_who_says(answer: &[u8]) -> anyhow::Result<String> {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let url = format!("postgres://a:hunter2@{}/a", listener.local_addr()?);
        let answering = async {
            let mut open = Vec::new();
            loop {
                let (mut stream, _) = listener.accept().await?;
                stream.write_all(answer).await?;
                open.push(stream);
            }
        };
        let options = read_url(&url)?;
        let error = tokio::select! {
            connected = connect_first(&url, &options) => connected.err().context("it connected")?,
            ended = answering => return ended,
        };
        Ok(format!("{error:#}"))
    }

    #[tokio::test]
    async fn a_server_that_is_not_ready_is_not_taken_for_one_that_is_not_there()
    -> anyhow::Result<()> {
        let mut starting = vec![b'E', 0, 0, 0, 53];
        starting.extend(b"SFATAL\0VFATAL\0C57P03\0Mthe system is starting up\0\0");
        let (starting, silent) = tokio::try_join!(
            refusal_of_one_who_says(&starting),
            refusal_of_one_who_says(&[])
        )?;
        assert!(starting.contains("is starting up"), "{starting}");
        assert!(!starting.contains("nothing answers"), "{starting}");
        assert!(silent.contains("nothing answers at 127.0.0.1:"), "{silent}");
        Ok(())
    }

    #[test]
    fn only_an_address_that_insists_on_tls_is_refused() {
        for (mode, is_fine) in [
            ("disable", true),
            ("allow", true),
            ("prefer", true),
            ("require", false),
            ("verify-ca", false),
            ("verify-full", false),
        ] {
            let read = read_url(&format!("postgres://a:hunter2@db/a?sslmode={mode}"));
            assert_eq!(read.is_ok(), is_fine, "{mode}");
        }
    }

    #[test]
    fn a_server_older_than_18_is_refused() {
        assert!(require_version(180_000).is_ok());
        assert!(require_version(190_001).is_ok());
        let error = require_version(170_009).unwrap_err().to_string();
        assert!(error.contains("version 17"), "{error}");
        let reference = include_str!("../../../docs/configuration.md");
        assert!(reference.contains(&error), "{error}");
        // One more for the lock of the server.
        let connections = format!("Up to {} connections", POOL_SIZE + BODY_POOL_SIZE + 1);
        assert!(reference.contains(&connections), "{connections}");
    }
}
