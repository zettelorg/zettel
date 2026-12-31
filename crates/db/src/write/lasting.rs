//! That a `COMMIT` is answered only when it is stored for good, and what became of one that was not answered.
//!
//! Where Postgres copies itself to other machines and is told to wait for them (`synchronous_standby_names`), a `COMMIT`
//! waits until they have the change. A limit on that wait would not undo it: Postgres gives up waiting, writes a warning,
//! and answers as if all was well, with the change on one machine alone. If that one is lost, so is what somebody was
//! told is saved. So whatever is told to anybody is committed without that limit (`statement_timeout`), and whoever waits
//! for the answer has a limit of their own, after which they say that they do not know.

use std::time::Duration;

use sqlx::{PgConnection, Postgres, Transaction};
use tokio::sync::oneshot;

use super::places::Place;
use crate::error::is_undone;
use crate::steps::statement;
use crate::{Db, DbError};

/// For a note that may be lost with the machine, such as when somebody was here: its `COMMIT` waits for nothing, so that
/// whoever only reads goes on while other machines are away. It is a condition of the statement that writes the note, and
/// always true. What is committed after it waits for the note as well, so none can be missing before a change that is
/// there.
macro_rules! waits_for_nothing {
    () => {
        "set_config('synchronous_commit', 'off', TRUE) IS NOT NULL"
    };
}
pub(crate) use waits_for_nothing;

/// How often to ask what became of a lost commit.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// The number that Postgres has for a transaction which has changed something. One server never gives it twice.
#[derive(Debug, Clone, PartialEq, Eq)]
struct TxNumber(String);

/// What a transaction leaves behind if it is committed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Leaves {
    /// It has changed nothing and locked nothing, so there is nothing to find out about it.
    Nothing,
    Changes(TxNumber),
}

/// The last statement before a `COMMIT`: from here on this transaction is not given up for the time that it takes.
/// It fails if a statement before it has failed.
async fn say_the_last(conn: &mut PgConnection) -> Result<Leaves, sqlx::Error> {
    let number: Option<String> = sqlx::query_scalar(
        "SELECT pg_current_xact_id_if_assigned()::text
           FROM set_config('statement_timeout', '0', TRUE)",
    )
    .fetch_one(conn)
    .await?;
    Ok(match number {
        Some(number) => Leaves::Changes(TxNumber(number)),
        None => Leaves::Nothing,
    })
}

/// A transaction that has said all it has to say, and can only be committed. Dropping it undoes it.
///
/// It has a [`Place`], and there is no other way to a `COMMIT` without the limit of Postgres. So there are never more of
/// those that nobody waits for than there are places.
#[derive(Debug)]
pub(crate) struct Ready {
    tx: Transaction<'static, Postgres>,
    place: Place,
    leaves: Leaves,
}

/// Why a `COMMIT` has not come to a good end.
#[derive(Debug)]
pub(super) enum Unstored {
    /// It is certain that nothing was stored.
    Undone(sqlx::Error),
    /// Nobody knows yet, and here is why. Call [`Unsettled::settle`].
    Unknown(anyhow::Error, Box<Unsettled>),
}

/// How long whoever has an answer waits until its transaction is undone. The answer is right without that.
const UNDO_LIMIT: Duration = Duration::from_secs(1);

/// Undoes a transaction and waits until that has happened. One that is only dropped is undone a moment later, when its
/// connection is given back: until then what it has locked is locked, and whoever asks next for a row that they do not wait
/// for (`SKIP LOCKED`, `NOWAIT`) hears of somebody else who is not there any more. So a function that answers without a
/// `COMMIT`, about what others ask for in that way, calls this first.
pub(crate) async fn undo(tx: Transaction<'static, Postgres>) {
    if let Err(error) = tokio::time::timeout(UNDO_LIMIT, tx.rollback()).await {
        tracing::debug!(%error, "a transaction is undone later");
    }
}

impl Ready {
    /// Undoes it: see [`undo`].
    pub(crate) async fn undo(self) {
        undo(self.tx).await;
    }

    /// Fails if a statement of the transaction has failed. Postgres would undo it at its `COMMIT` and call that a success.
    pub(crate) async fn make(
        mut tx: Transaction<'static, Postgres>,
        place: Place,
    ) -> Result<Self, sqlx::Error> {
        let leaves = say_the_last(&mut tx).await?;
        Ok(Self { tx, place, leaves })
    }

    /// Commits, and waits for the answer for `limit`. Only a task that goes on when nobody waits for it any more may call
    /// this, or a `COMMIT` that was sent would be forgotten.
    pub(super) async fn commit(self, limit: Duration) -> Result<(), Unstored> {
        let Self { tx, place, leaves } = self;
        // Dropped at the limit: that gives the connection back to the pool, which waits a moment for the answer and closes
        // the connection if there is none. A connection that waited here would be missing for everybody else, for as long
        // as the machines are away which the `COMMIT` waits for.
        let cause = match tokio::time::timeout(limit, tx.commit()).await {
            Ok(Ok(())) => return Ok(()),
            Ok(Err(error)) if is_undone(&error) => return Err(Unstored::Undone(error)),
            Ok(Err(lost)) => lost.into(),
            Err(elapsed) => anyhow::Error::from(elapsed).context("COMMIT does not answer"),
        };
        place.is_in_doubt();
        let unsettled = Box::new(Unsettled { leaves, place });
        Err(Unstored::Unknown(cause, unsettled))
    }
}

/// A change of which nobody knows whether it is stored. It keeps its place until it is known.
#[derive(Debug)]
pub(super) struct Unsettled {
    leaves: Leaves,
    place: Place,
}

impl Unsettled {
    /// Waits until it is known what became of it, one way or the other. That can take as long as the machines are away
    /// which it waits for. It ends as well when the server closes its connections.
    pub(super) async fn settle(self, db: &Db) {
        let Self { leaves, place } = self;
        if let Leaves::Changes(number) = &leaves {
            while !db.pool.is_closed() && fate(db, number).await == Fate::Open {
                tokio::time::sleep(ASK_AGAIN).await;
            }
        }
        drop(place);
    }
}

impl Db {
    /// Commits what is on pages, of which nobody is told by [`Db::signals`]. It goes on when nobody waits for it any more.
    ///
    /// # Errors
    ///
    /// [`DbError::OutcomeUnknown`] if the answer does not come within `limit`. Otherwise it is certain that nothing was
    /// stored.
    pub(crate) async fn commit_body(&self, ready: Ready, limit: Duration) -> Result<(), DbError> {
        let (tell, told) = oneshot::channel();
        let db = self.clone();
        self.commits.spawn(async move {
            let unsettled = match ready.commit(limit).await {
                Ok(()) => {
                    let _ = tell.send(Ok(()));
                    return;
                }
                Err(Unstored::Undone(error)) => {
                    let _ = tell.send(Err(error.into()));
                    return;
                }
                Err(Unstored::Unknown(cause, unsettled)) => {
                    let _ = tell.send(Err(DbError::OutcomeUnknown(cause)));
                    unsettled
                }
            };
            unsettled.settle(&db).await;
        });
        // Only a fault in there leaves no answer, and then nobody knows.
        told.await
            .unwrap_or_else(|gone| Err(DbError::OutcomeUnknown(gone.into())))
    }

    /// Whether what people type is held back, because nobody knows of so much that was saved before whether it is stored.
    #[must_use]
    pub fn holds_back_saves(&self) -> bool {
        self.places.are_all_in_doubt(super::Lane::Bodies)
    }
}

/// What Postgres knows of a commit that was not answered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fate {
    /// It may still be stored.
    Open,
    /// It is stored or undone, and stays so.
    Over,
}

async fn fate(db: &Db, TxNumber(number): &TxNumber) -> Fate {
    let status = sqlx::query_scalar("SELECT pg_xact_status($1::text::xid8)");
    let status: Result<Option<String>, DbError> =
        statement(status.bind(number).fetch_one(&db.pool)).await;
    match status {
        Ok(Some(status)) if status == "in progress" => Fate::Open,
        // Or so long ago that Postgres does not remember it.
        Ok(_) => Fate::Over,
        Err(DbError::Unavailable(_)) => Fate::Open,
        // The server was replaced by one that has never come as far as this number, so it does not have the change.
        Err(
            error @ (DbError::OutcomeUnknown(_)
            | DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_)),
        ) => {
            tracing::info!(
                ?error,
                "the database does not know a change that it did not answer"
            );
            Fate::Over
        }
    }
}

#[cfg(test)]
#[path = "lasting_tests.rs"]
mod tests;
