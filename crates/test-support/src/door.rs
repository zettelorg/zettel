//! A door in the database of a test, for acting in the middle of something at a moment that the test names.
//!
//! A trigger, a function or a `DO` block of the test says `PERFORM wait_at_door();` at the statement that the
//! test is about. While the door is shut, whoever comes there stays there, and the test waits for that with
//! [`TestDb::until_at_door`] instead of hoping that some time is enough. Then it does what it wants to do in the
//! middle, and opens the door.
//!
//! The door is a row that the function looks for, and not a lock: a server ends a wait for a lock after a few
//! seconds by itself, and a session that holds a lock has to be the one that lets go of it.

use anyhow::Result;

use crate::{Seen, TestDb, until_seen};

/// Looks every hundredth of a second, for ten minutes at most: a test that ends without opening the door leaves
/// nothing that waits for ever. This is the one place where a test has Postgres sleep to hold something up.
const INSTALL: [&str; 2] = [
    "CREATE TABLE IF NOT EXISTS door (shut BOOL)",
    "CREATE OR REPLACE FUNCTION wait_at_door() RETURNS void LANGUAGE plpgsql AS $$ BEGIN
       FOR looked IN 1..60000 LOOP
         EXIT WHEN NOT EXISTS (SELECT 1 FROM door);
         PERFORM pg_sleep(0.01);
       END LOOP;
     END $$",
];

/// Whoever waits at the door.
const WAITING: &str = "SELECT pid::text FROM pg_stat_activity
                        WHERE datname = current_database() AND wait_event = 'PgSleep'";

impl TestDb {
    /// Makes `wait_at_door()`, with the door open. Before the first statement that names it.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn install_door(&self) -> Result<()> {
        for sql in INSTALL {
            self.run(sql, &[]).await?;
        }
        Ok(())
    }

    /// From now on, whoever comes to `wait_at_door()` waits there.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn shut_door(&self) -> Result<()> {
        self.install_door().await?;
        self.run("INSERT INTO door VALUES (true)", &[]).await?;
        Ok(())
    }

    /// Lets everybody who waits at the door go on.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn open_door(&self) -> Result<()> {
        self.run("DELETE FROM door", &[]).await?;
        Ok(())
    }

    /// Waits until at least so many statements wait at the door.
    ///
    /// # Errors
    ///
    /// Fails as [`until_seen`] does.
    pub async fn until_at_door(&self, count: usize) -> Result<()> {
        until_seen("statements wait at the door", async || {
            let now = self.texts(WAITING, &[]).await?.len();
            Ok(if now >= count {
                Seen::Yes(())
            } else {
                Seen::NotYet(format!("{now} of {count} are there"))
            })
        })
        .await
    }
}
