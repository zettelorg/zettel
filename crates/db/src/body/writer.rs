//! Which server may write bodies, and starting one.

use std::pin::pin;
use std::time::Duration;

use anyhow::{Context as _, bail};
use sqlx::{Connection as _, PgConnection, PgExecutor};
use tokio::time::Instant;
use uuid::Uuid;
use zettel_collab::WriterEpoch;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::lock::{Asks, OF_A_COMMAND, PATIENCE, Patience, ServerLock, Waiting};
use crate::connect::{NEWER, Tables, Use, connect_pools, read_url};
use crate::error::is_locked;
use crate::reach::reach;
use crate::{Db, DbError};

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
    ///
    /// If this server stops answering in the middle of it, Postgres gives the transaction up after 10 s, on
    /// whatever connection it is, or a new server would wait for longer than it does.
    pub(super) async fn hold(&self, conn: &mut PgConnection) -> Result<(), DbError> {
        let holding = sqlx::query(
            "SELECT set_config('idle_in_transaction_session_timeout', '10s', TRUE)
               FROM server_writer WHERE epoch = $1 FOR SHARE",
        );
        let found = holding.bind(self.epoch.0).fetch_optional(conn).await?;
        found.map(drop).ok_or_else(|| Fenced.into())
    }
}

impl Writer {
    /// Makes this the server that may write.
    ///
    /// The lock on the table is for its queue. Whoever holds the right to write shares the row, and Postgres
    /// lets others share it as well who come later than an `UPDATE` that waits. An old server that saves all
    /// the time would keep a new one waiting for as long as it does.
    async fn announce(&self, conn: &mut PgConnection, limit: Duration) -> Result<(), sqlx::Error> {
        let mut tx = conn.begin().await?;
        sqlx::query("SELECT set_config('lock_timeout', $1, TRUE)")
            .bind(format!("{}ms", limit.as_millis()))
            .execute(&mut *tx)
            .await?;
        sqlx::query("LOCK TABLE server_writer IN EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        sqlx::query(
            "INSERT INTO server_writer (epoch) VALUES ($1)
             ON CONFLICT (singleton) DO UPDATE SET epoch = EXCLUDED.epoch, started_at = now()",
        )
        .bind(self.epoch.0)
        .execute(&mut *tx)
        .await?;
        saying(
            limit,
            "waiting until the copies of the database have the start of this server. Are the other machines there that \
             synchronous_standby_names of Postgres is about?",
            tx.commit(),
        )
        .await
    }
}

pub(super) async fn stored_epoch(
    conn: impl PgExecutor<'_>,
) -> Result<Option<WriterEpoch>, DbError> {
    let epoch = sqlx::query_scalar("SELECT epoch FROM server_writer");
    Ok(epoch.fetch_optional(conn).await?.map(WriterEpoch))
}

/// What a server gets when it starts.
#[derive(Debug)]
pub struct Started {
    pub db: Db,
    pub lock: ServerLock,
    pub writer: Writer,
}

/// Connects to `database_url` as the only server of this database.
///
/// It waits up to 5 minutes for Postgres to answer, and says every 5 s why it does not. What waiting cannot help with,
/// such as a wrong password, ends it at once.
///
/// It waits up to 30 s for the server before it, and says every 5 s what for: first for its lock, and then for
/// what it is still storing, because a server can have lost its lock without knowing it. Then it stores a new
/// epoch, and applies the migrations after that: the old one cannot save any more once the tables change under
/// it. On the very first start there is no table for the epoch yet, and it goes the other way round.
///
/// All of it runs on the connection that holds the lock, so nothing is done without it.
///
/// # Errors
///
/// Fails if the database is unreachable or older than Postgres 18, if a migration fails, if another server does
/// not make way, and if a connection is not a session of its own, as behind a pooler in transaction mode.
pub async fn start(database_url: &str) -> anyhow::Result<Started> {
    start_with(database_url, PATIENCE).await
}

pub(super) async fn start_with(database_url: &str, patience: Patience) -> anyhow::Result<Started> {
    let options = read_url(database_url)?;
    let waiting = Waiting::connect(database_url, &options, patience).await?;
    let db = connect_pools(options).await?;
    let began = Instant::now();
    // The connection of the pool goes back at the end of this block: before the wait for the lock, and before
    // the migrations.
    let own = {
        let mut other = db.body_pool.acquire().await?;
        waiting.own_session(&mut other).await?
    };
    let mut lock = own.take(began, patience, Asks::Server).await?;
    let writer = take_over(&mut lock, began, patience).await?;
    Ok(Started { db, lock, writer })
}

/// Brings the database at `database_url` up to date and starts no server: for `zettel migrate`.
///
/// It waits for Postgres for some seconds only, because somebody sits before it. It asks for the lock as [`start`] does,
/// and as patiently, so it changes nothing beside a server that runs.
/// Where a migration is to apply, it does to the database what a start does, in the same order: a server that
/// has lost its lock without knowing it can save no text once the tables have changed. Where none is, it changes
/// no row at all, so that a backup which is brought here to be looked at stays what it was. Tables of a newer
/// version it leaves alone. Then it lets go of the lock.
///
/// # Errors
///
/// Fails as [`start`] does. A server that runs on this database is one of the reasons, or another `zettel migrate`
/// that is at work in it, and then nothing is changed.
pub async fn migrate(database_url: &str) -> anyhow::Result<()> {
    migrate_with(database_url, OF_A_COMMAND).await
}

pub(super) async fn migrate_with(database_url: &str, patience: Patience) -> anyhow::Result<()> {
    let options = read_url(database_url)?;
    let waiting = Waiting::connect(database_url, &options, patience).await?;
    let mut other = reach(database_url, &options, Use::Changes, patience.reach).await?;
    let began = Instant::now();
    let own = waiting.own_session(&mut other).await?;
    other.close().await.context("closing a connection")?;
    let mut lock = own.take(began, patience, Asks::Migration).await?;
    match lock.tables().await? {
        // Only here a table changes, and only after whoever wrote before is shut out.
        Tables::None | Tables::Older => {
            take_over(&mut lock, began, patience).await?;
        }
        // Nothing is to apply, and nothing is written. The migrator has the last word on that.
        Tables::These => lock.migrate().await?,
        Tables::Newer => bail!(NEWER),
    }
    lock.release().await
}

/// What only the holder of the lock does to the database when it begins.
async fn take_over(
    lock: &mut ServerLock,
    began: Instant,
    patience: Patience,
) -> anyhow::Result<Writer> {
    let is_first: bool = sqlx::query_scalar("SELECT to_regclass('server_writer') IS NULL")
        .fetch_one(lock.conn())
        .await?;
    // It can take long by itself, and as long as the copies of the database are away.
    let what = "bringing the tables up to date";
    if is_first {
        saying(patience.say, what, lock.migrate()).await?;
    }
    let writer = new_epoch(lock.conn(), began, patience).await?;
    if !is_first {
        saying(patience.say, what, lock.migrate()).await?;
    }
    forgive_newer_schema(lock.conn()).await?;
    Ok(writer)
}

/// Nobody can save after this who has started before. It waits for the saves that are being stored, and those
/// that come meanwhile wait behind it.
async fn new_epoch(
    conn: &mut PgConnection,
    began: Instant,
    patience: Patience,
) -> anyhow::Result<Writer> {
    let writer = Writer {
        epoch: WriterEpoch(Uuid::now_v7()),
    };
    while let Err(error) = writer.announce(conn, patience.say).await {
        if !is_locked(&error) {
            return Err(anyhow::Error::from(error).context("telling other servers to stop writing"));
        }
        let holders = holders_of_the_right(conn).await?;
        if began.elapsed() >= patience.limit {
            bail!(
                "another Zettel server has not finished what it was writing in this database. Stop it \
                 first. Its sessions: {holders}"
            );
        }
        tracing::warn!(%holders, "waiting for what another server is writing in this database");
    }
    Ok(writer)
}

/// Does this for as long as it takes, and writes into the log every now and then what it waits for.
async fn saying<T>(every: Duration, what: &str, work: impl Future<Output = T>) -> T {
    let mut work = pin!(work);
    loop {
        match tokio::time::timeout(every, &mut work).await {
            Ok(done) => return done,
            Err(_elapsed) => tracing::warn!("{what}"),
        }
    }
}

/// The sessions that have the right to write, and how long their transactions are open.
async fn holders_of_the_right(conn: &mut PgConnection) -> Result<String, sqlx::Error> {
    let holders: Option<String> = sqlx::query_scalar(
        "SELECT string_agg(format('%s (%s for %s s)', a.pid, a.state,
                                  round(EXTRACT(EPOCH FROM now() - a.xact_start))), ', ' ORDER BY a.pid)
           FROM pg_stat_activity a
          WHERE a.pid IN (SELECT l.pid FROM pg_locks l
                           WHERE l.relation = 'server_writer'::regclass AND l.granted)",
    )
    .fetch_one(conn)
    .await?;
    Ok(holders.unwrap_or_else(|| "none any more".to_owned()))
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

#[cfg(test)]
#[path = "writer_tests.rs"]
mod tests;
