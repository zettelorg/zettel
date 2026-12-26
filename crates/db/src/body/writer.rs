//! Which server may write bodies, and starting one.

use std::fmt;
use std::time::Duration;

use anyhow::{Context as _, anyhow, bail};
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection as _, PgConnection, PgExecutor};
use tokio::time::Instant;
use uuid::Uuid;
use zettel_collab::WriterEpoch;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use crate::connect::{
    SIGN_OF_LIFE, connect_one, connect_pools, migrate, read_url, refuse_old_server,
};
use crate::{Db, DbError};

/// "ZETTEL". The key is per database.
const LOCK: i64 = 99_253_814_052_172;

/// How long a new server waits for the one before it to end, and how often it says so.
#[derive(Debug, Clone, Copy)]
pub(super) struct Patience {
    pub(super) limit: Duration,
    pub(super) say: Duration,
    pub(super) ask: Duration,
}

const PATIENCE: Patience = Patience {
    limit: Duration::from_secs(30),
    say: Duration::from_secs(5),
    ask: Duration::from_millis(250),
};

/// Has Postgres end the lock's session some 20 s after the machine at the other end has vanished. By
/// default it would notice after two hours, and until then no other server could start.
const KEEPALIVE: [(&str, u32); 3] = [
    ("tcp_keepalives_idle", 5),
    ("tcp_keepalives_interval", 5),
    ("tcp_keepalives_count", 3),
];

/// The right to write bodies, for as long as nobody starts another server on the same database. Every
/// function that writes one takes it, and compares it in its transaction.
#[derive(Debug, Clone)]
pub struct Writer {
    epoch: WriterEpoch,
}

/// Another server has started since, so this one must not write any more, and trying again does not help.
/// It is the cause of the error that a function gives which was called with an old [`Writer`].
#[derive(Debug, Clone, Copy, thiserror::Error)]
#[error("another server writes in this database now")]
pub struct Fenced;

impl From<Fenced> for DbError {
    fn from(fenced: Fenced) -> Self {
        Self::Internal(fenced.into())
    }
}

impl Writer {
    /// This start of the server. It stands beside everything that it writes.
    #[must_use]
    pub fn epoch(&self) -> WriterEpoch {
        self.epoch
    }

    /// Makes sure that this is the server which may write, and stays so until the transaction is over: a new
    /// one waits for it. It has to be the first statement of a transaction that writes a body.
    pub(super) async fn hold(&self, conn: &mut PgConnection) -> Result<(), DbError> {
        let found = sqlx::query("SELECT 1 FROM server_writer WHERE epoch = $1 FOR SHARE")
            .bind(self.epoch.0)
            .fetch_optional(conn)
            .await?;
        found.map(drop).ok_or_else(|| Fenced.into())
    }

    /// Whether this is the server which may write, at this moment.
    pub(super) async fn check(&self, conn: impl PgExecutor<'_>) -> Result<(), DbError> {
        if stored_epoch(conn).await? == Some(self.epoch) {
            Ok(())
        } else {
            Err(Fenced.into())
        }
    }
}

async fn stored_epoch(conn: impl PgExecutor<'_>) -> Result<Option<WriterEpoch>, DbError> {
    let epoch = sqlx::query_scalar("SELECT epoch FROM server_writer");
    Ok(epoch.fetch_optional(conn).await?.map(WriterEpoch))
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

/// What a server gets when it starts.
#[derive(Debug)]
pub struct Started {
    pub db: Db,
    pub lock: ServerLock,
    pub writer: Writer,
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

/// Connects to `database_url` as the only server of this database.
///
/// It waits up to 30 s for the lock and says so every 5 s. Then it stores a new epoch, and applies the
/// migrations after that: a server that has lost its lock without knowing it cannot save any more once
/// the tables change under it. On the very first start there is no table for the epoch yet, and it goes the
/// other way round.
///
/// All of it runs on the connection that holds the lock, so nothing is done without it.
///
/// # Errors
///
/// Fails as [`connect_and_migrate`](crate::connect_and_migrate) does, and if another server keeps the lock.
pub async fn start(database_url: &str) -> anyhow::Result<Started> {
    start_with(database_url, PATIENCE).await
}

pub(super) async fn start_with(database_url: &str, patience: Patience) -> anyhow::Result<Started> {
    let options = read_url(database_url)?;
    let for_lock = options.clone().options(KEEPALIVE);
    let mut lock = ServerLock {
        conn: connect_one(for_lock.clone()).await?,
        options: for_lock,
    };
    refuse_old_server(&mut lock.conn).await?;
    lock.wait(patience).await?;
    let writer = take_over(&mut lock.conn).await?;
    Ok(Started {
        db: connect_pools(options).await?,
        lock,
        writer,
    })
}

async fn take_over(conn: &mut PgConnection) -> anyhow::Result<Writer> {
    let is_first: bool = sqlx::query_scalar("SELECT to_regclass('server_writer') IS NULL")
        .fetch_one(&mut *conn)
        .await?;
    if is_first {
        migrate(conn).await?;
    }
    let writer = new_epoch(conn).await?;
    if !is_first {
        migrate(conn).await?;
    }
    forgive_newer_schema(conn).await?;
    Ok(writer)
}

/// Nobody can save after this who has started before. It waits for the saves that are being stored, and those
/// that come meanwhile wait behind it.
///
/// The lock on the table is for its queue. Whoever holds the right to write shares the row, and Postgres lets
/// others share it as well who come later than an `UPDATE` that waits. An old server that saves all the time
/// would keep a new one waiting for as long as it does.
async fn new_epoch(conn: &mut PgConnection) -> anyhow::Result<Writer> {
    let epoch = Uuid::now_v7();
    let mut tx = conn.begin().await?;
    sqlx::query("LOCK TABLE server_writer IN EXCLUSIVE MODE")
        .execute(&mut *tx)
        .await
        .context("waiting for the saves of another server")?;
    sqlx::query(
        "INSERT INTO server_writer (epoch) VALUES ($1)
         ON CONFLICT (singleton) DO UPDATE SET epoch = EXCLUDED.epoch, started_at = now()",
    )
    .bind(epoch)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    let epoch = WriterEpoch(epoch);
    Ok(Writer { epoch })
}

/// Pages that an older server could not read, because a newer one had written them, are not damaged for one
/// that knows their schema.
async fn forgive_newer_schema(conn: &mut PgConnection) -> anyhow::Result<()> {
    let forgiven = sqlx::query(
        "UPDATE page_doc SET damage = NULL WHERE damage = 'schema' AND schema_version <= $1",
    )
    .bind(i32::try_from(DOC_SCHEMA_VERSION)?)
    .execute(conn)
    .await?;
    if forgiven.rows_affected() > 0 {
        let pages = forgiven.rows_affected();
        tracing::info!(pages, "pages of a newer server can be read again");
    }
    Ok(())
}

/// Asks for the lock without waiting. Whoever has it already gets it again.
async fn try_lock(conn: &mut PgConnection) -> Result<bool, DbError> {
    let locked = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)");
    Ok(locked.bind(LOCK).fetch_one(conn).await?)
}

impl ServerLock {
    async fn wait(&mut self, patience: Patience) -> anyhow::Result<()> {
        let began = Instant::now();
        let mut said = began;
        while !try_lock(&mut self.conn).await? {
            if began.elapsed() >= patience.limit {
                bail!(
                    "another Zettel server is running on this database. Stop it first: two servers \
                     would overwrite what people type"
                );
            }
            if said.elapsed() >= patience.say {
                said = Instant::now();
                tracing::warn!("waiting for another server on this database to stop");
            }
            tokio::time::sleep(patience.ask).await;
        }
        Ok(())
    }

    /// Makes sure that the lock is still held.
    ///
    /// # Errors
    ///
    /// Fails if the connection does not answer in time, or does not hold the lock. That may be somebody
    /// else's by now: stop saving, and call [`ServerLock::take_back`].
    pub async fn check(&mut self) -> Result<(), DbError> {
        if in_time(try_lock(&mut self.conn)).await? {
            return Ok(());
        }
        let error = anyhow!("another session has the lock of the server");
        Err(DbError::Unavailable(error))
    }

    /// Asks once for the lock without waiting for it, and compares the epoch. It uses the old connection if
    /// that answers again, because then its session still has the lock, and else a new one.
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
    Ok(if epoch != Some(writer.epoch) {
        TakenBack::Replaced
    } else if is_held {
        TakenBack::Yes
    } else {
        TakenBack::Held
    })
}

async fn in_time<T>(answer: impl Future<Output = Result<T, DbError>>) -> Result<T, DbError> {
    let answer = tokio::time::timeout(SIGN_OF_LIFE, answer).await;
    answer.unwrap_or_else(|late| Err(DbError::Unavailable(late.into())))
}

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
