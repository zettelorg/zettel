//! Committing, and telling the rest of the server about it: at once, or as soon as anybody can know.

use std::time::Duration;

use sqlx::{PgConnection, Postgres, Transaction};
use tokio::sync::oneshot;
use tokio::time::Instant;
use zettel_api::{Made, UserId, WorkspaceId};

use super::lasting::{Ready, Unstored, undo};
use super::places::{Entrance, Lane, Place};
use crate::once::{By, Naming};
use crate::public::Ended;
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

/// An open transaction. Dropping it undoes it.
#[derive(Debug)]
pub(super) struct Open {
    tx: Transaction<'static, Postgres>,
    pub(super) place: Place,
    pub(super) db: Db,
    /// The turn in the workspace that this writes in. It ends when the change is announced.
    pub(super) turn: Option<Turn>,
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
    /// Public links that end with this, for a second look after the commit: see `public/due.rs`.
    pub(super) links: Ended,
}

impl Open {
    /// The transaction for a change that was entered, in the name of `by`. It waits for its place first.
    ///
    /// The only way to one for whatever somebody asks for, so no change that has a name is made without
    /// storing it: see [`crate::once`]. It is the first thing that is stored, while this holds nothing that
    /// others wait for.
    pub(super) async fn begin(
        (db, entrance): (&Db, Entrance),
        by: By,
        turn: Option<Turn>,
        began: Instant,
    ) -> Result<Self, DbError> {
        let asked_by = by.asked_by();
        let pool = match entrance.lane() {
            Lane::Requests => &db.pool,
            Lane::Bodies => &db.body_pool,
        };
        let patience = pool.options().get_acquire_timeout();
        let place = entrance.place(patience).await?;
        let tx = pool.begin().await;
        let mut tx = tx.map_err(|error| place.explain(error.into()))?;
        let naming = Naming::begin(&mut tx, by).await?;
        Ok(Self {
            tx,
            place,
            db: db.clone(),
            turn,
            naming,
            asked_by,
            made: None,
            began,
            also: Vec::new(),
            links: Ended::new(),
        })
    }

    /// Says whose link it was that the transaction was opened for: see [`By::Holder`].
    pub(super) async fn is_by(&mut self, user: UserId) -> Result<(), DbError> {
        self.asked_by = AskedBy::Somebody(Author::at_browser(user));
        self.naming.is_by(&mut self.tx, user).await
    }

    /// See [`undo`].
    pub(super) async fn undo(self) {
        undo(self.tx).await;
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

    async fn commit_and_announce(self, committed: Committed, tell: Tell) {
        let last = match self.last_words().await {
            Ok(last) => last,
            Err(undone) => {
                let _ = tell.send(Err(undone));
                return;
            }
        };
        let Last {
            ready,
            db,
            turn,
            also,
            links,
            asked_by,
        } = last;
        let (cause, unsettled) = match ready.commit(COMMIT_LIMIT).await {
            Ok(()) => {
                db.hub.announce(committed, asked_by);
                also.into_iter()
                    .for_each(|more| db.hub.announce(more, asked_by));
                db.link_ends.look_again(links);
                let _ = tell.send(Ok(()));
                return;
            }
            Err(Unstored::Undone(error)) => {
                let _ = tell.send(Err(error.into()));
                return;
            }
            Err(Unstored::Unknown(cause, unsettled)) => (cause, unsettled),
        };
        // Postgres may or may not have committed.
        db.hub.announce(Committed::Resync, AskedBy::Nobody);
        drop(turn);
        let _ = tell.send(Err(DbError::OutcomeUnknown(cause)));
        unsettled.settle(&db).await;
        // The first one may have come before the commit landed, and whoever loaded the old state
        // then would never learn of a revocation.
        db.hub.announce(Committed::Resync, AskedBy::Nobody);
        db.link_ends.look_again(links);
    }

    /// Fails if a statement has failed: see [`Ready::make`]. A caller that went on after an error would otherwise
    /// announce what never happened.
    ///
    /// Fails as well if there is not enough time left to wait for the answer to a `COMMIT`.
    async fn last_words(self) -> Result<Last, DbError> {
        let Self {
            mut tx,
            place,
            db,
            turn,
            naming,
            made,
            began,
            also,
            links,
            asked_by,
        } = self;
        if began.elapsed() > LIMIT_BEFORE_COMMIT {
            let error = anyhow::anyhow!("a write took too long before its COMMIT, and is undone");
            return Err(DbError::Unavailable(error));
        }
        if let Naming::Awaited(_) = naming {
            let error = anyhow::anyhow!("a change by a link does not say whose it is");
            return Err(DbError::Internal(error));
        }
        let words = async {
            if let (Naming::Claimed(claim), Some((made, workspace))) = (naming, made) {
                claim.note(&mut tx, made, workspace).await?;
            }
            Ready::make(tx, place).await
        };
        let ready = match tokio::time::timeout(PROBE_LIMIT, words).await {
            Ok(ready) => ready?,
            Err(elapsed) => {
                let error = anyhow::Error::from(elapsed);
                return Err(DbError::Unavailable(error.context("nothing was committed")));
            }
        };
        Ok(Last {
            ready,
            db,
            turn,
            also,
            links,
            asked_by,
        })
    }
}

/// A transaction that is about to be committed, and what is needed after that.
struct Last {
    ready: Ready,
    db: Db,
    turn: Option<Turn>,
    also: Vec<Committed>,
    links: Ended,
    asked_by: AskedBy,
}

/// Tells the caller how the commit went. They may be gone.
type Tell = oneshot::Sender<Result<(), DbError>>;
