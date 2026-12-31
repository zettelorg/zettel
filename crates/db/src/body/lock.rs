//! The lock of the server, and what only its holder does: changing the tables.
//!
//! One server runs on a database, and it holds this lock for as long as it runs. `zettel migrate` asks for the
//! same lock in the same way and holds it while it works, so nobody changes the tables under a server that runs.
//! A lock that is held is therefore a server, or a `zettel migrate`.
//!
//! The migrations are in this module, and nothing outside it can run them. The one way to them is
//! [`ServerLock::migrate`], and the one way to a [`ServerLock`] is [`OwnSession::take`], which gives it once the
//! lock is held.

use std::fmt;
use std::time::Duration;

use anyhow::{Context as _, anyhow, bail, ensure};
use sqlx::migrate::Migrator;
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection as _, PgConnection};
use tokio::time::Instant;

use super::sessions::require_sessions;
use super::writer::{Writer, stored_epoch};
use crate::DbError;
use crate::connect::{ReadOnly, SIGN_OF_LIFE, Tables, Use, refuse_old_server, tables_of};
use crate::reach::{FOR_A_COMMAND, FOR_A_SERVER, reach};

/// "ZETTEL". The key is per database.
const LOCK: i64 = 99_253_814_052_172;

/// The SQL migrations in the workspace's top-level `migrations/`, embedded at compile time. The test harness
/// (`zettel-test-support`) applies the same folder to its template database.
static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");

/// Every migration that this program knows, by its version and its checksum: for whoever compares a database
/// with them, and changes nothing.
pub(crate) fn known_migrations() -> Vec<(i64, Vec<u8>)> {
    let known = MIGRATOR.iter();
    known
        .map(|one| (one.version, one.checksum.to_vec()))
        .collect()
}

/// How long whoever wants the lock waits: for Postgres, and then for the server that has the lock to end, and how often
/// it says so.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    /// For Postgres to answer at all.
    pub(super) reach: Duration,
    pub(super) limit: Duration,
    pub(super) say: Duration,
    pub(super) ask: Duration,
}

/// Of a server that starts. Nobody sits before it, and it is of no use to anybody without Postgres.
pub(super) const PATIENCE: Patience = Patience {
    reach: FOR_A_SERVER,
    limit: Duration::from_secs(30),
    say: Duration::from_secs(5),
    ask: Duration::from_millis(250),
};

/// Of `zettel migrate`, which somebody has typed.
pub(super) const OF_A_COMMAND: Patience = Patience {
    reach: FOR_A_COMMAND,
    ..PATIENCE
};

/// Has Postgres end the lock's session some 20 s after the machine at the other end has vanished: the first
/// three if it was silent, and the last one, in milliseconds, if an answer was on its way. By default it would
/// notice after two hours, and until then no other server could start.
const VANISHED: [(&str, u32); 4] = [
    ("tcp_keepalives_idle", 5),
    ("tcp_keepalives_interval", 5),
    ("tcp_keepalives_count", 3),
    ("tcp_user_timeout", 20_000),
];

/// Who asks for the lock. Each is told in its own words what to do when somebody keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Asks {
    /// A server that starts.
    Server,
    /// `zettel migrate`, which starts none.
    Migration,
}

impl Asks {
    /// Whoever keeps the lock is a server, or a `zettel migrate` that has a long migration to apply, as the one
    /// of a restore has. Nobody can tell which, so the words are right for both.
    fn refusal(self) -> &'static str {
        match self {
            Self::Server => {
                "another Zettel server is running on this database, or `zettel migrate` is at work in it. Stop \
                 the server first, or wait for `zettel migrate` to end: two servers would overwrite what people \
                 type"
            }
            Self::Migration => {
                "a Zettel server is running on this database, or another `zettel migrate` is at work in it, and \
                 the tables must not change under either. Stop the server first, or wait for the other one to \
                 end. An update needs no more than that: the new version brings the database up to date when it \
                 starts"
            }
        }
    }
}

/// A connection of its own that is going to ask for the lock, and does not have it.
pub(super) struct Waiting {
    conn: PgConnection,
    options: PgConnectOptions,
}

impl Waiting {
    /// The first connection of a program, so what it says of a wrong address is for whoever wrote it.
    pub(super) async fn connect(
        database_url: &str,
        options: &PgConnectOptions,
        patience: Patience,
    ) -> anyhow::Result<Self> {
        let options = options.clone().options(VANISHED);
        let conn = reach(database_url, &options, Use::Changes, patience.reach).await?;
        Ok(Self { conn, options })
    }

    /// Makes sure that a lock which this connection takes is its own. Behind a pooler that gives each transaction
    /// to another session it would be nobody's, so that is refused before anybody asks for it.
    ///
    /// `other` is a second connection of the same program, and is needed for this alone: whoever lent it has it
    /// back before the lock is waited for.
    ///
    /// # Errors
    ///
    /// Fails if a connection is not a session of its own, and if Postgres is too old.
    pub(super) async fn own_session(
        mut self,
        other: &mut PgConnection,
    ) -> anyhow::Result<OwnSession> {
        require_sessions(&mut self.conn, other).await?;
        refuse_old_server(&mut self.conn).await?;
        Ok(OwnSession(self))
    }
}

/// A [`Waiting`] that is known to be a session of its own. Only it can ask for the lock.
pub(super) struct OwnSession(Waiting);

impl OwnSession {
    /// Waits for the lock until `patience` is over, counted from `began`, and says every now and then what for.
    ///
    /// # Errors
    ///
    /// Fails if somebody else has the lock and keeps it: in the words of whoever `asks`.
    pub(super) async fn take(
        self,
        began: Instant,
        patience: Patience,
        asks: Asks,
    ) -> anyhow::Result<ServerLock> {
        let Waiting { mut conn, options } = self.0;
        let mut said = began;
        while !try_lock(&mut conn).await? {
            if began.elapsed() >= patience.limit {
                bail!(asks.refusal());
            }
            if said.elapsed() >= patience.say {
                said = Instant::now();
                tracing::warn!(
                    "waiting for another server on this database to stop, or for `zettel migrate` to end"
                );
            }
            tokio::time::sleep(patience.ask).await;
        }
        Ok(ServerLock { conn, options })
    }
}

/// A connection of its own that holds the advisory lock 99253814052172 ("ZETTEL"). The key is per database.
pub struct ServerLock {
    conn: PgConnection,
    options: PgConnectOptions,
}

/// Without the options, which have the password.
impl fmt::Debug for ServerLock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ServerLock").finish_non_exhaustive()
    }
}

/// What came of asking for the lock again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TakenBack {
    /// The lock is held again, and nobody has written in between.
    Yes,
    /// Another session has it. It may be of a server that is about to stop, or the one that this server had
    /// before, which Postgres has not given up yet.
    Held,
    /// Another server has started since. This one must not write any more.
    Replaced,
}

/// Asks for the lock without waiting. Whoever has it already gets it again.
///
/// A copy of the database gives it to anybody who asks: it keeps locks of its own. So whoever is connected to one, or to
/// a server that was just replaced by one, has not got the lock, whatever that says.
async fn try_lock(conn: &mut PgConnection) -> Result<bool, DbError> {
    let locked = sqlx::query_as(
        "SELECT pg_try_advisory_lock($1), current_setting('transaction_read_only')::bool",
    );
    let (is_held, is_read_only): (bool, bool) = locked.bind(LOCK).fetch_one(conn).await?;
    if is_read_only {
        return Err(sqlx::Error::from(ReadOnly).into());
    }
    Ok(is_held)
}

impl ServerLock {
    /// The connection that holds the lock. What a start does to the database is done on it, so that nothing of
    /// it goes on once the lock is gone.
    pub(super) fn conn(&mut self) -> &mut PgConnection {
        &mut self.conn
    }

    /// Which version the tables are of, so whether [`ServerLock::migrate`] would change one. Nobody else applies
    /// a migration while this session has the lock, so the answer stays true that long.
    ///
    /// # Errors
    ///
    /// Fails if Postgres does not answer.
    pub(super) async fn tables(&mut self) -> anyhow::Result<Tables> {
        tables_of(&mut self.conn).await
    }

    /// Applies every pending migration, on the connection that holds the lock.
    ///
    /// # Errors
    ///
    /// Fails if a migration fails, and before the first one if this session does not hold the lock any more,
    /// as after [`ServerLock::take_back`] has found it with somebody else.
    pub(super) async fn migrate(&mut self) -> anyhow::Result<()> {
        ensure!(
            try_lock(&mut self.conn).await?,
            "the lock of the server is not held any more, so the tables stay as they are"
        );
        // Otherwise Postgres says at each start that a table is there already, and the log has it.
        sqlx::query("SET client_min_messages = warning")
            .execute(&mut self.conn)
            .await
            .context("asking Postgres to say less")?;
        let applied = MIGRATOR.run(&mut self.conn).await;
        applied.context("applying migrations")
    }

    /// Gives the lock up at once, for whoever comes next, and ends the connection.
    ///
    /// # Errors
    ///
    /// Fails if Postgres does not answer. Its session ends then, and the lock with it.
    pub(super) async fn release(mut self) -> anyhow::Result<()> {
        sqlx::query("SELECT pg_advisory_unlock_all()")
            .execute(&mut self.conn)
            .await
            .context("giving up the lock of the server")?;
        self.conn.close().await.context("closing a connection")
    }

    /// Makes sure that the lock is still held.
    ///
    /// # Errors
    ///
    /// Fails if the connection does not answer in time, does not hold the lock, or leads to a server that takes no
    /// changes any more. The lock may be somebody
    /// else's by now: stop saving, and call [`ServerLock::take_back`].
    pub async fn check(&mut self) -> Result<(), DbError> {
        if in_time(try_lock(&mut self.conn)).await? {
            return Ok(());
        }
        let error = anyhow!("another session has the lock of the server");
        Err(DbError::Unavailable(error))
    }

    /// Asks once for the lock without waiting for it, and compares the epoch. It uses the old connection if
    /// that answers again, because then its session still has the lock, and else a new one. It takes a new one as well
    /// if the old one leads to a server that takes no changes any more: another one has taken its place.
    ///
    /// # Errors
    ///
    /// Fails if the database does not answer. Try again.
    pub async fn take_back(&mut self, writer: &Writer) -> Result<TakenBack, DbError> {
        if let Ok(taken) = in_time(ask(&mut self.conn, writer)).await {
            return Ok(taken);
        }
        let mut conn = in_time(async {
            let conn = PgConnection::connect_with(&self.options).await;
            conn.map_err(DbError::from)
        })
        .await?;
        let taken = in_time(ask(&mut conn, writer)).await?;
        // Whatever came of it, the old one is of no use any more.
        self.conn = conn;
        Ok(taken)
    }
}

async fn ask(conn: &mut PgConnection, writer: &Writer) -> Result<TakenBack, DbError> {
    let is_held = try_lock(conn).await?;
    let epoch = stored_epoch(conn).await?;
    Ok(if epoch != Some(writer.epoch()) {
        TakenBack::Replaced
    } else if is_held {
        TakenBack::Yes
    } else {
        TakenBack::Held
    })
}

/// Sooner than `crate::steps::in_time`: until this is known, nothing is saved.
async fn in_time<T>(answer: impl Future<Output = Result<T, DbError>>) -> Result<T, DbError> {
    let answer = tokio::time::timeout(SIGN_OF_LIFE, answer).await;
    answer.unwrap_or_else(|late| Err(DbError::Unavailable(late.into())))
}

#[cfg(test)]
#[path = "lock_tests.rs"]
pub(super) mod tests;
