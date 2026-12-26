//! Which server may write bodies, and starting one.

use sqlx::PgConnection;
use zettel_collab::WriterEpoch;

use crate::connect::is_alive;
use crate::stub::not_built;
use crate::{Db, DbError};

/// The right to write bodies, for as long as nobody starts another server on the same database. Every
/// function that writes one takes it, and compares it in its transaction.
#[derive(Debug, Clone)]
pub struct Writer {
    epoch: WriterEpoch,
}

impl Writer {
    /// This start of the server. It stands beside everything that it writes.
    #[must_use]
    pub fn epoch(&self) -> WriterEpoch {
        self.epoch
    }
}

/// A connection of its own that holds the advisory lock 99253814052172 ("ZETTEL"). The key is per database.
#[derive(Debug)]
pub struct ServerLock {
    conn: PgConnection,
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
    /// Another server has it. It may be one that is about to stop.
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
/// # Errors
///
/// Fails as [`connect_and_migrate`](crate::connect_and_migrate) does, and if another server keeps the lock.
pub async fn start(_database_url: &str) -> anyhow::Result<Started> {
    Ok(not_built()?)
}

impl ServerLock {
    /// Asks the connection for a sign of life. As long as it answers, the lock is held.
    ///
    /// # Errors
    ///
    /// Fails if it does not answer in time. The lock may be somebody else's by now: stop saving, and call
    /// [`ServerLock::take_back`].
    pub async fn check(&mut self) -> Result<(), DbError> {
        is_alive(&mut self.conn).await?;
        Ok(())
    }

    /// Connects again, asks once for the lock without waiting for it, and compares the epoch.
    ///
    /// # Errors
    ///
    /// Fails if the database does not answer. Try again.
    pub async fn take_back(&mut self, _writer: &Writer) -> Result<TakenBack, DbError> {
        not_built()
    }
}
