//! Committing, and telling the rest of the server about it: at once, or as soon as anybody can know.

use std::pin::pin;
use std::time::Duration;

use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time::Instant;
use zettel_api::{Made, UserId, WorkspaceId};

use crate::connect::STATEMENT_LIMIT;
use crate::error::is_undone;
use crate::once::{By, Naming, Unnamed};
use crate::queue::Turn;
use crate::signal::{AskedBy, Author};
use crate::{Committed, Db, DbError};

/// How long a write may take before its `COMMIT`, waiting included. After that it is undone.
pub(super) const LIMIT_BEFORE_COMMIT: Duration = Duration::from_secs(12);
/// How long the connection may take to say that nothing has failed so far.
const PROBE_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 3 });
/// How long a `COMMIT` may take before its outcome counts as unknown. Tests do not wait that long.
///
/// Postgres checks every page that was changed here, so this is what decides how many pages one change may
/// have: see `MOST` in `tree::moves`.
const COMMIT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 12 });
/// The three together. Whoever stops waiting for a write earlier than that cannot say whether it was stored.
pub const WRITE_LIMIT: Duration = Duration::from_secs(12 + 3 + 12);
/// How often to ask whether a lost commit is over.
const ASK_AGAIN: Duration = Duration::from_secs(1);

/// An open transaction. Dropping it undoes it.
#[derive(Debug)]
pub(super) struct Open {
    tx: Transaction<'static, Postgres>,
    pub(super) db: Db,
    /// The turn in the workspace that this writes in. It ends when the change is announced.
    pub(super) turn: Option<Turn>,
    pub(super) row: Row,
    /// The name of the change, if whoever asked for it gave it one.
    naming: Naming,
    /// By `By`, which every transaction is opened with. So what somebody has changed is remembered for their next
    /// search (`search/own.rs`) without a word from the function that writes.
    asked_by: AskedBy,
    /// What is new, and in which workspace if it is in one.
    pub(super) made: Option<(Made, Option<WorkspaceId>)>,
    /// When the caller began to wait for this transaction.
    pub(super) began: Instant,
    /// What else is announced after the commit: see `WriteTx::signal_in`.
    pub(super) also: Vec<Committed>,
}

/// The row of the workspace that a transaction writes in, by whose lock others can tell when it is over.
#[derive(Debug, Clone, Copy)]
pub(super) enum Row {
    /// It holds the row's lock, if it writes in a workspace at all.
    Locked,
    /// The transaction made it. Until it is committed, asking for the lock finds nothing.
    New,
    /// It does not hold the lock, so having it says nothing about this transaction.
    NotLocked,
}

impl Open {
    /// A transaction on a connection of `pool`, in the name of `by`.
    ///
    /// The only way to one for whatever somebody asks for, so no change that has a name is made without
    /// storing it: see [`crate::once`]. It is the first thing that is stored, while this holds nothing that
    /// others wait for.
    pub(super) async fn begin(
        (db, pool): (&Db, &PgPool),
        by: By,
        turn: Option<Turn>,
        row: Row,
        began: Instant,
    ) -> Result<Self, DbError> {
        let asked_by = by.asked_by();
        let mut tx = pool.begin().await?;
        let naming = Naming::begin(&mut tx, by).await?;
        Ok(Self {
            tx,
            db: db.clone(),
            turn,
            row,
            naming,
            asked_by,
            made: None,
            began,
            also: Vec::new(),
        })
    }

    /// Says whose link it was that the transaction was opened for: see [`By::Holder`].
    pub(super) async fn is_by(&mut self, user: UserId) -> Result<(), DbError> {
        self.asked_by = AskedBy::Somebody(Author::at_browser(user));
        self.naming.is_by(&mut self.tx, user).await
    }

    pub(super) fn conn(&mut self) -> &mut PgConnection {
        &mut self.tx
    }

    /// Commits, then announces. Both happen in a task of their own, so a client that disconnects
    /// now cannot separate them: a revocation that is stored is also announced.
    pub(super) async fn commit(self, committed: Committed) -> Result<(), DbError> {
        let commits = self.db.commits.clone();
        let (tell, told) = oneshot::channel();
        commits.spawn(self.commit_and_announce(committed, tell));
        told.await
            .unwrap_or_else(|gone| Err(DbError::Internal(gone.into())))
    }

    async fn commit_and_announce(mut self, committed: Committed, tell: Tell) {
        if let Err(undone) = self.check().await {
            let _ = tell.send(Err(undone));
            return;
        }
        let Self {
            tx,
            db,
            turn,
            row,
            also,
            asked_by,
            ..
        } = self;
        let mut commit = Box::pin(tx.commit());
        let answer = tokio::time::timeout(COMMIT_LIMIT, &mut commit).await;
        // Whether the connection has answered, if only that it is lost.
        let (outcome, answered) = match answer {
            Ok(Ok(())) => {
                db.hub.announce(committed, asked_by);
                also.into_iter()
                    .for_each(|more| db.hub.announce(more, asked_by));
                let _ = tell.send(Ok(()));
                return;
            }
            Ok(Err(error)) if is_undone(&error) => {
                let _ = tell.send(Err(error.into()));
                return;
            }
            Ok(Err(lost)) => (lost.into(), true),
            Err(elapsed) => {
                let error = anyhow::Error::from(elapsed).context("COMMIT does not answer");
                (error, false)
            }
        };
        // Postgres may or may not have committed.
        db.hub.announce(Committed::Resync, AskedBy::Nobody);
        drop(turn);
        let _ = tell.send(Err(DbError::OutcomeUnknown(outcome)));
        let locked = match row {
            Row::Locked => committed.workspace_id(),
            Row::New | Row::NotLocked => None,
        };
        let over = settle(&db, locked);
        if answered {
            over.await;
        } else {
            answer_or_over(&mut commit, over).await;
        }
        // Gives the connection back to the pool, which closes one that is silent.
        drop(commit);
        // The first one may have come before the commit landed, and whoever loaded the old state
        // then would never learn of a revocation.
        db.hub.announce(Committed::Resync, AskedBy::Nobody);
    }

    /// Fails if a statement has failed. Postgres undoes such a transaction at `COMMIT` and calls
    /// that a success, so a caller that went on after an error would announce what never happened.
    ///
    /// Fails as well if there is not enough time left to wait for the answer to a `COMMIT`.
    async fn check(&mut self) -> Result<(), DbError> {
        if self.began.elapsed() > LIMIT_BEFORE_COMMIT {
            let error = anyhow::anyhow!("a write took too long before its COMMIT, and is undone");
            return Err(DbError::Unavailable(error));
        }
        if let Naming::Awaited(_) = self.naming {
            let error = anyhow::anyhow!("a change by a link does not say whose it is");
            return Err(DbError::Internal(error));
        }
        let probe = async {
            match (self.naming, self.made) {
                (Naming::Claimed(claim), Some((made, workspace))) => {
                    claim.note(&mut self.tx, made, workspace).await
                }
                (Naming::Claimed(_) | Naming::Awaited(_) | Naming::None, _) => {
                    let probe = sqlx::query("SELECT 1").execute(&mut *self.tx);
                    probe.await.map(drop)
                }
            }
        };
        match tokio::time::timeout(PROBE_LIMIT, probe).await {
            Ok(answer) => answer.map_err(DbError::from),
            Err(elapsed) => {
                let error = anyhow::Error::from(elapsed);
                Err(DbError::Unavailable(error.context("nothing was committed")))
            }
        }
    }
}

/// Tells the caller how the commit went. They may be gone.
type Tell = oneshot::Sender<Result<(), DbError>>;

/// Waits for the late answer to a `COMMIT`, or until it is known to be over without one: when the
/// connection has gone silent, there will never be an answer.
async fn answer_or_over(
    commit: &mut (impl Future<Output = Result<(), sqlx::Error>> + Unpin),
    over: impl Future<Output = ()>,
) {
    let mut over = pin!(over);
    let is_lost = tokio::select! {
        answer = commit => answer.is_err(),
        () = &mut over => false,
    };
    if is_lost {
        over.await;
    }
}

/// Waits until a commit that did not answer is over, one way or the other. `locked` is the workspace
/// whose lock it holds.
async fn settle(db: &Db, locked: Option<WorkspaceId>) {
    let Some(workspace_id) = locked else {
        // There is no lock to ask for. It is over at the latest when Postgres stops the statement,
        // and most likely much sooner, so tell everyone once more on the way.
        let soon = STATEMENT_LIMIT / 6;
        tokio::time::sleep(soon).await;
        db.hub.announce(Committed::Resync, AskedBy::Nobody);
        tokio::time::sleep(STATEMENT_LIMIT - soon).await;
        return;
    };
    // The commit holds the workspace's lock until it is over.
    while let Err(DbError::Unavailable(_)) =
        db.write_as_invitee(workspace_id, Unnamed::Machine).await
    {
        if db.pool.is_closed() {
            return;
        }
        tokio::time::sleep(ASK_AGAIN).await;
    }
}
