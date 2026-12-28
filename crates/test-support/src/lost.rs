//! A database that is of no use to anybody from one `COMMIT` on.
//!
//! What a change answers with has to be read before its `COMMIT`. A look after it fails when the database goes
//! away at that moment, and then a change that is stored is told as failed: whoever asked for it does it again, or
//! believes that it is not there. A test loses the database with the commit itself, so that nothing but the commit
//! comes between the two, and the fault shows every time.

use crate::TestDb;

/// A row that a transaction stores. The database is lost with the `COMMIT` that stores the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stored {
    /// The name of a change, which every request with a `Change-Key` stores before anything else.
    NameOfChange,
    /// A session. Whoever signs in is known only afterwards, and stores no name.
    Session,
}

/// Two triggers that run inside the `COMMIT` of a transaction with a new row in `$table`. The first only makes
/// the second wait until everything else is done that a `COMMIT` does here, such as looking at the access lists of
/// the pages that have changed. The second gives the schema another name, so every table is unknown to the statements
/// that come after it, on every connection. That is part of the transaction: it holds exactly if the commit does.
macro_rules! lost_after {
    ($table:literal) => {
        concat!(
            "CREATE TABLE at_the_end (times integer NOT NULL);
             INSERT INTO at_the_end VALUES (0);
             CREATE FUNCTION wait_for_the_end() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 UPDATE at_the_end SET times = times + 1;
                 RETURN NULL;
             END $$;
             CREATE FUNCTION lose_the_database() RETURNS trigger LANGUAGE plpgsql AS $$
             BEGIN
                 IF to_regnamespace('public') IS NOT NULL THEN
                     ALTER SCHEMA public RENAME TO lost;
                 END IF;
                 RETURN NULL;
             END $$;
             CREATE CONSTRAINT TRIGGER lose_the_database AFTER UPDATE ON at_the_end
                 DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION lose_the_database();
             CREATE CONSTRAINT TRIGGER wait_for_the_end AFTER INSERT ON ",
            $table,
            " DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION wait_for_the_end();"
        )
    };
}

/// Whether [`TestDb::lose_after`] has happened.
const IS_LOST: &str = "SELECT 'lost' WHERE to_regnamespace('lost') IS NOT NULL";

const FIND_AGAIN: &str = "ALTER SCHEMA lost RENAME TO public;
                          DROP FUNCTION wait_for_the_end() CASCADE;
                          DROP TABLE at_the_end;
                          DROP FUNCTION lose_the_database();";

impl TestDb {
    /// From the `COMMIT` of the next transaction that stores such a row, every statement of everybody fails. The
    /// commit itself goes through, with all that the transaction has written.
    ///
    /// # Errors
    ///
    /// Fails if this was called before.
    pub async fn lose_after(&self, stored: Stored) -> anyhow::Result<()> {
        self.load(match stored {
            Stored::NameOfChange => lost_after!("done_changes"),
            Stored::Session => lost_after!("sessions"),
        })
        .await
    }

    /// Whether the database is lost by now: the transaction that [`TestDb::lose_after`] waited for is stored.
    ///
    /// # Errors
    ///
    /// Fails if Postgres does not answer.
    pub async fn is_lost(&self) -> anyhow::Result<bool> {
        Ok(!self.texts(IS_LOST, &[]).await?.is_empty())
    }

    /// Makes the database what it was, with what was stored when it was lost, for a test that looks at that.
    ///
    /// # Errors
    ///
    /// Fails if it is not lost.
    pub async fn find_again(&self) -> anyhow::Result<()> {
        self.load(FIND_AGAIN).await
    }
}
