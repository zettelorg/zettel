//! Connecting. Bringing the tables up to date is for whoever holds the lock of the server: `body/lock.rs`.

use std::time::Duration;

use anyhow::{Context as _, bail, ensure};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions, PgSslMode};
use sqlx::{Connection as _, PgConnection, PgPool, Row as _};

use crate::Db;
use crate::body::known_migrations;
use crate::reach::{FOR_A_COMMAND, SPECIAL, may_be_cut, reach};

/// The oldest Postgres the SQL here runs on, as `server_version_num` writes it.
const OLDEST_SERVER: i32 = 180_000;

pub(crate) const POOL_SIZE: u32 = 20;

/// For bodies: four that save, one that tries again, and three that settle.
pub(crate) const BODY_POOL_SIZE: u32 = 8;

/// How long a connection stays open that nobody uses. It has the plans of its statements with it, which a new one has to
/// make again. None is kept for longer (`min_connections`): the pool would open those again by itself after a break, in tries that
/// take up to five minutes, and all that time whoever asks for a connection could have two fewer.
const KEPT_IDLE: Duration = Duration::from_secs(30 * 60);

/// Fail requests fast while the database is down instead of queueing them
/// behind sqlx's 30 s default.
const ACQUIRE_TIMEOUT: Duration = Duration::from_secs(5);

/// The longest a statement may run. The `COMMIT` of a change has no such limit: see `write/lasting.rs`.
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

/// Connects to change accounts, beside a running server or without one, with the connections and the limits that a
/// server has. It applies no migration: an older server may be running, and would find tables that it does not
/// know.
///
/// # Errors
///
/// Fails if the database is unreachable or older than Postgres 18, or if its tables are not those of this
/// version of Zettel.
pub async fn connect_to_change(database_url: &str) -> anyhow::Result<Db> {
    let options = read_url(database_url)?;
    require_this_version(database_url, &options, Use::Changes).await?;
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
    require_this_version(database_url, &options, Use::Looks).await?;
    let options = limited(options).options([
        // Reading a large table once takes minutes. Reading a page has a limit of its own.
        ("statement_timeout", "0"),
        // To find one row in a small table Postgres likes to read all of it, and would then fail for every row if
        // one block cannot be read.
        ("enable_seqscan", "off"),
    ]);
    let pool = connect_with(pool_of(Use::Looks, INSPECTING), options).await?;
    Ok(Db::from_pool(pool))
}

async fn require_this_version(
    database_url: &str,
    options: &PgConnectOptions,
    purpose: Use,
) -> anyhow::Result<()> {
    let mut one = reach(database_url, options, purpose, FOR_A_COMMAND).await?;
    refuse_old_server(&mut one).await?;
    refuse_other_tables(&mut one).await?;
    one.close().await.context("closing a connection")
}

/// Which version of Zettel the tables of a database are of, as this program sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tables {
    /// There is nothing of Zettel.
    None,
    /// Every migration that is applied is one of this program, and one of them is missing.
    Older,
    /// The migrations of this program, and no other.
    These,
    /// A migration is applied that this program does not know, or knows with other content.
    Newer,
}

/// Asks a database which migrations it has, and compares them with the ones of this program. One that has
/// begun and not ended counts as missing.
///
/// # Errors
///
/// Fails if Postgres does not answer.
pub(crate) async fn tables_of(conn: &mut PgConnection) -> anyhow::Result<Tables> {
    let has_any: bool = sqlx::query_scalar("SELECT to_regclass('_sqlx_migrations') IS NOT NULL")
        .fetch_one(&mut *conn)
        .await
        .context("looking for the tables of Zettel")?;
    if !has_any {
        return Ok(Tables::None);
    }
    let applied: Vec<(i64, Vec<u8>)> =
        sqlx::query_as("SELECT version, checksum FROM _sqlx_migrations WHERE success")
            .fetch_all(conn)
            .await
            .context("asking which version of Zettel the database is of")?;
    let ours = known_migrations();
    Ok(if !applied.iter().all(|one| ours.contains(one)) {
        Tables::Newer
    } else if applied.len() < ours.len() {
        // All of them are ours and each is there once, so fewer of them is one that is missing.
        Tables::Older
    } else {
        Tables::These
    })
}

/// What every program says that finds [`Tables::Newer`] and so changes nothing.
pub(crate) const NEWER: &str = "this database is of a newer version of Zettel than this program. Use the `zettel` of that version";

async fn refuse_other_tables(conn: &mut PgConnection) -> anyhow::Result<()> {
    match tables_of(conn).await? {
        Tables::These => Ok(()),
        Tables::None => bail!(
            "there is nothing of Zettel in this database. Is it the right one, and was the backup restored into it?"
        ),
        Tables::Newer => bail!(NEWER),
        Tables::Older => bail!(
            "this database is of an older version of Zettel. If a server of that version is still running, use its \
             own `zettel`. If none is, `zettel migrate` brings the database up to date, as the start of a server does"
        ),
    }
}

/// How Postgres plans the statements of a server, on every connection.
pub const PLANNER: [(&str, &str); 3] = [
    // The planner expects far more access lists than there are, and Postgres then compiles queries that
    // take a few milliseconds. The compiling takes several hundred.
    ("jit", "off"),
    // What it takes to read a block that is not beside the last one. By itself Postgres reckons with a disk that turns,
    // four times as much as for the next one, and reads a whole table where a few looks into an index would do.
    ("random_page_cost", "1.1"),
    // One plan for all values of a statement, made when a connection first runs it. By itself Postgres makes one for the
    // values of each of the first five times, which takes longer than the statement, and then the same one as this.
    // So every statement has to be good with it: `tests/db/plans` compares the two.
    ("plan_cache_mode", "force_generic_plan"),
];

/// `COMMIT` is answered when it is on the disk, and not before.
pub(crate) const DURABLE: (&str, &str) = ("synchronous_commit", "on");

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
    // Even if the owner of the database has turned it off to have it faster: people are told "Saved",
    // and which server may write has to be known after a crash as well.
    Ok(options.options(PLANNER).options([DURABLE]))
}

fn limited(options: PgConnectOptions) -> PgConnectOptions {
    options.options(LIMITS.map(|(name, limit)| (name, format!("{}ms", limit.as_millis()))))
}

/// The connections that a server works with.
pub(crate) async fn connect_pools(options: PgConnectOptions) -> anyhow::Result<Db> {
    let options = limited(options);
    let for_bodies = options.clone().options([BODY_LOCK_LIMIT]);
    let pool = |connections| pool_of(Use::Changes, connections);
    Ok(Db::from_pools(
        connect_with(pool(POOL_SIZE), options).await?,
        connect_with(pool(BODY_POOL_SIZE), for_bodies).await?,
    ))
}

/// How long a connection has to answer when it is given back.
pub(crate) const SIGN_OF_LIFE: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 5 });

/// The same when somebody waits for it. Less than [`ACQUIRE_TIMEOUT`], so that after a break of the network
/// the next one is tried, and not each dead connection makes one request or one save fail.
const SIGN_OF_LIFE_NOW: Duration = Duration::from_secs(1);

/// What a program does on its connections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Use {
    /// It changes something. A server that takes no changes is of no use to it, however well it answers.
    Changes,
    /// It only looks, so any server will do, and its own connections change nothing either.
    Looks,
}

/// Postgres answers, and takes no changes: it is the copy of another one, or was the first one until a moment ago.
/// After a while the same address most likely leads to the one that does take them.
#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error(
    "this Postgres takes no changes now, as a copy of another one does, or one that was just replaced"
)]
pub(crate) struct ReadOnly;

/// As an error of the connection, because that is what is wrong: the pool closes it, and the next one may lead to
/// another server.
impl From<ReadOnly> for sqlx::Error {
    fn from(read_only: ReadOnly) -> Self {
        Self::Io(std::io::Error::other(read_only))
    }
}

/// Asks a connection for a sign of life, and in the same round trip whether what it leads to can still be used for
/// `purpose`. sqlx asks for the first as well, but waits for as long as it takes, and a connection whose other end went
/// silent would be missing from the pool until the operating system gives up on it, many minutes later. The second
/// nobody else asks: a server that was replaced goes on to answer, and every change on it would fail for as long as the
/// connection is kept. An error makes the pool close it.
pub(crate) async fn is_of_use(
    conn: &mut PgConnection,
    purpose: Use,
    limit: Duration,
) -> Result<(), sqlx::Error> {
    // Not prepared, so it is one round trip also on a connection that is new.
    let asked = sqlx::raw_sql("SHOW transaction_read_only").fetch_one(conn);
    let answer = tokio::time::timeout(limit, asked).await;
    let answer = answer.map_err(|elapsed| sqlx::Error::Io(elapsed.into()))??;
    let read_only: String = answer.try_get(0)?;
    match purpose {
        Use::Changes if read_only != "off" => Err(ReadOnly.into()),
        Use::Changes | Use::Looks => Ok(()),
    }
}

/// Connections like those of a server, of which none stays open for itself.
#[cfg(test)]
pub(crate) async fn connect(options: PgConnectOptions, connections: u32) -> anyhow::Result<PgPool> {
    connect_with(pool_of(Use::Changes, connections), options).await
}

fn pool_of(purpose: Use, connections: u32) -> PgPoolOptions {
    PgPoolOptions::new()
        .max_connections(connections)
        .idle_timeout(KEPT_IDLE)
        .acquire_timeout(ACQUIRE_TIMEOUT)
        .test_before_acquire(false)
        .after_connect(move |conn, _| Box::pin(is_of_use(conn, purpose, SIGN_OF_LIFE_NOW)))
        .before_acquire(move |conn, _| {
            Box::pin(async move {
                is_of_use(conn, purpose, SIGN_OF_LIFE_NOW).await?;
                Ok(true)
            })
        })
        .after_release(move |conn, _| {
            Box::pin(async move {
                is_of_use(conn, purpose, SIGN_OF_LIFE).await?;
                Ok(true)
            })
        })
}

async fn connect_with(pool: PgPoolOptions, options: PgConnectOptions) -> anyhow::Result<PgPool> {
    let connected = pool.connect_with(options).await;
    connected.context("connecting to DATABASE_URL")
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
    use zettel_api::WorkspaceId;
    use zettel_test_support::TestDb;

    use super::*;
    use crate::DbError;
    use crate::write::MOST_LEFT_BEHIND;

    #[tokio::test]
    async fn waiting_for_a_lock_ends_as_unavailable() -> anyhow::Result<()> {
        let test_db = TestDb::new().await?;
        let db = connect_to_change(&test_db.url()).await?;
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

        for pool in [&db.pool, &db.body_pool] {
            assert_eq!(pool.options().get_min_connections(), 0);
        }

        // Also where a test hands its own connections to a server.
        for pool in [&db.pool, test_db.pool()] {
            let jit: String = sqlx::query_scalar("SHOW jit").fetch_one(pool).await?;
            assert_eq!(jit, "off");
        }
        // The database of the tests has it off.
        for (name, set) in [
            ("synchronous_commit", "on"),
            ("lock_timeout", "1000"),
            ("statement_timeout", "30000"),
            ("jit", "off"),
            ("random_page_cost", "1.1"),
            ("plan_cache_mode", "force_generic_plan"),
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
        let left_behind = format!("up to {MOST_LEFT_BEHIND} more");
        assert!(reference.contains(&left_behind), "{left_behind}");
    }
}
