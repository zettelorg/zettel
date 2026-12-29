//! A door in the database of a test, for acting in the middle of something at a moment that the test names.
//!
//! A trigger, a function or a `DO` block of the test says `PERFORM wait_at_door();` at the statement that the
//! test is about. While the door is shut, whoever comes there stays there, and the test waits for that with
//! [`TestDb::until_at_door`] instead of hoping that some time is enough. Then it does what it wants to do in the
//! middle, and opens the door.
//!
//! The door is a lock that nothing else knows. The test holds it alone on a connection that is for nothing
//! else, because only the session that took a lock can let go of it, and whoever comes to the door asks to
//! share it. So nobody looks again and again: Postgres wakes them when the test lets go. A test that ends
//! without opening the door leaves nobody who waits, because that connection ends with it.

use anyhow::Result;
use sqlx::postgres::PgConnectOptions;
use sqlx::{Connection as _, PgConnection};
use tokio::sync::Mutex;

use crate::{Seen, TestDb, until_seen};

/// The lock: "door" as a number, and nothing that the server takes.
macro_rules! key {
    () => {
        "1685024626, 0"
    };
}

/// A server ends a wait for a lock after a few seconds (`lock_timeout`), which is not what holds somebody at the
/// door: inside the function there is no such limit. The limit of a statement is still there.
const INSTALL: &str = concat!(
    "CREATE OR REPLACE FUNCTION wait_at_door() RETURNS void LANGUAGE plpgsql
     SET lock_timeout = 0 AS $$ BEGIN
       PERFORM pg_advisory_lock_shared(",
    key!(),
    ");
       PERFORM pg_advisory_unlock_shared(",
    key!(),
    ");
     END $$"
);

const SHUT: &str = concat!("SELECT pg_advisory_lock(", key!(), ")");
const OPEN: &str = concat!("SELECT pg_advisory_unlock(", key!(), ")");

/// Whoever waits at the door, and for nothing else.
const AT_THE_DOOR: &str = concat!(
    "SELECT pid::text FROM pg_locks
      WHERE locktype = 'advisory' AND NOT granted AND (classid, objid) = (",
    key!(),
    ")
        AND database = (SELECT oid FROM pg_database WHERE datname = current_database())"
);

/// Whoever waits for a lock that is not the door.
const AT_A_LOCK: &str = concat!(
    "SELECT pid::text FROM pg_stat_activity AS session
      WHERE datname = current_database() AND wait_event_type = 'Lock'
        AND NOT EXISTS (
            SELECT 1 FROM pg_locks AS asked
             WHERE asked.pid = session.pid AND NOT asked.granted
               AND asked.locktype = 'advisory' AND (asked.classid, asked.objid) = (",
    key!(),
    "))"
);

/// The connection that holds the door shut, while it is.
#[derive(Debug, Default)]
pub(crate) struct Door(Mutex<Option<PgConnection>>);

impl Door {
    async fn shut(&self, database: &PgConnectOptions) -> Result<()> {
        let mut held = self.0.lock().await;
        if held.is_none() {
            let mut holder = PgConnection::connect_with(database).await?;
            sqlx::query(SHUT).execute(&mut holder).await?;
            *held = Some(holder);
        }
        Ok(())
    }

    /// When this has answered, nobody is held any more.
    async fn open(&self) -> Result<()> {
        if let Some(mut holder) = self.0.lock().await.take() {
            sqlx::query(OPEN).execute(&mut holder).await?;
            holder.close().await?;
        }
        Ok(())
    }
}

impl TestDb {
    /// Makes `wait_at_door()`, with the door as it is. Before the first statement that names it.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn install_door(&self) -> Result<()> {
        self.run(INSTALL, &[]).await?;
        Ok(())
    }

    /// From now on, whoever comes to `wait_at_door()` waits there.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn shut_door(&self) -> Result<()> {
        self.install_door().await?;
        self.door.shut(&self.pool().connect_options()).await
    }

    /// Lets everybody who waits at the door go on.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn open_door(&self) -> Result<()> {
        self.door.open().await
    }

    /// Waits until at least so many statements wait at the door.
    ///
    /// # Errors
    ///
    /// Fails as [`until_seen`] does.
    pub async fn until_at_door(&self, count: usize) -> Result<()> {
        let what = "statements wait at the door";
        self.until_so_many(what, count, Self::at_the_door).await
    }

    /// Waits until at least so many statements wait for a lock that another session holds, which is how a test
    /// knows that somebody has come to the point at which they have to wait. Whoever waits at the door is not
    /// among them.
    ///
    /// # Errors
    ///
    /// Fails as [`until_seen`] does.
    pub async fn until_waiting(&self, count: usize) -> Result<()> {
        let what = "statements wait for a lock";
        self.until_so_many(what, count, Self::at_a_lock).await
    }

    /// How many statements wait at the door now.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn at_the_door(&self) -> Result<usize> {
        Ok(self.texts(AT_THE_DOOR, &[]).await?.len())
    }

    /// How many statements wait now for a lock that is not the door.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn at_a_lock(&self) -> Result<usize> {
        Ok(self.texts(AT_A_LOCK, &[]).await?.len())
    }

    async fn until_so_many(
        &self,
        what: &str,
        count: usize,
        wait: impl AsyncFn(&Self) -> Result<usize>,
    ) -> Result<()> {
        until_seen(what, async || {
            let now = wait(self).await?;
            Ok(if now >= count {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{now} of {count} wait"))
            })
        })
        .await
    }
}
