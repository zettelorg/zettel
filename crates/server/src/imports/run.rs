//! What a server does for imports beside answering requests: one step for one import, and then one for the next whose
//! turn it is.
//!
//! Everything here can be stopped at any moment, and begins again where the database says that it was, because what a
//! step finds or makes is stored at its end. Between two steps there is nothing that cannot be had again: what stays in
//! memory only saves opening the archive anew.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use zettel_api::{ApiErrorCode, ImportId, ImportProblem};
use zettel_db::body::{Fenced, Writer};
use zettel_db::imports::{ImportJob, ImportStage, Progress};
use zettel_db::{Db, DbError, Refusal, in_time};
use zettel_import::ImportError;

use super::archive::problem;
use super::memory::Purse;
use super::pages::MakeError;
use super::reader::{Broken, Trouble};
use super::session::Kept;
use super::steps::Memo;
use crate::AppState;
use crate::cpu::{Cpu, CpuPanic, Lane};

/// How often to look whether there is something to do. Mostly somebody says so.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// How often to ask whether an import that is computed for a long time still has to be done.
const ASK_AGAIN: Duration = Duration::from_secs(2);

/// How long the work on one step of an analysis may take. The worst note that the limits allow takes a small part of
/// that, so whatever takes longer will never end.
const LONGEST_STEP: Duration = Duration::from_secs(30 * 60);

/// The longest turn, however long somebody's export takes to open: whoever has ten notes waits for it.
const LONGEST_TURN: Duration = Duration::from_secs(60);

/// Why there is nothing more to do for an import now.
#[derive(Debug)]
pub(super) enum Halt {
    /// The server is about to stop.
    Stopping,
    /// It was cancelled, or its workspace is gone.
    Over,
    /// Something was in the way that will not be there the next time.
    Again,
    /// Others need the memory now.
    NoMemory,
    /// It takes more than was asked for, and is to be asked for that.
    MoreMemory,
    Problem(ImportProblem),
    Database(DbError),
    Bug(anyhow::Error),
}

impl From<DbError> for Halt {
    fn from(error: DbError) -> Self {
        Self::Database(error)
    }
}

impl From<CpuPanic> for Halt {
    fn from(panic: CpuPanic) -> Self {
        Self::Bug(panic.into())
    }
}

impl From<ImportError> for Halt {
    fn from(error: ImportError) -> Self {
        let problem = problem(&error);
        // It is not about what is in the archive then, so somebody has to know more of it.
        match problem == ImportProblem::Internal {
            true => Self::Bug(error.into()),
            false => Self::Problem(problem),
        }
    }
}

impl From<MakeError> for Halt {
    fn from(error: MakeError) -> Self {
        match error {
            MakeError::Export(error) => error.into(),
            MakeError::NoRoom => Self::MoreMemory,
            MakeError::Bug(error) => Self::Bug(error),
        }
    }
}

/// Whether there is more to do after an import was looked at.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Next {
    /// At once.
    Look,
    /// For the next import: this one has to wait for memory, and another may need less.
    Pass,
    /// When the database is back.
    Wait,
    /// Another server writes in this database now.
    Never,
}

/// What stays in memory between two turns.
#[derive(Debug, Default)]
struct Between {
    memos: HashMap<ImportId, Memo>,
    /// The export of the import that had the last turn.
    kept: Option<Kept>,
    turn: Option<Turn>,
}

/// The steps that an import has one after the other.
#[derive(Debug, Clone, Copy)]
struct Turn {
    import: ImportId,
    begun: Instant,
}

impl Between {
    /// Whether the turn is not over yet. All turns are as long as the longest that any of these imports needs. So
    /// whoever has something that takes long to open, or to work on, gets no more time than anybody else.
    fn goes_on(&self, turn: &Turn) -> bool {
        let needed = self.memos.values().map(Memo::turn);
        let length = needed.max().unwrap_or_default().min(LONGEST_TURN);
        turn.begun.elapsed() < length
    }

    fn begin_turn(&mut self, import: ImportId) {
        let begun = Instant::now();
        self.turn = Some(Turn { import, begun });
        self.memos.entry(import).or_default().longest_step = Duration::ZERO;
    }

    /// There is nothing to do for it now. If there is again, it begins like any other.
    fn end_turn(&mut self) {
        if let Some(turn) = self.turn.take() {
            self.memos.remove(&turn.import);
        }
        self.kept = None;
    }
}

/// What an import needs of the server.
#[derive(Debug)]
pub(super) struct Worker {
    pub(super) db: Db,
    pub(super) writer: Writer,
    pub(super) purse: Purse,
    pub(super) longest_step: Duration,
    cpu: Cpu,
    /// The server is about to stop.
    stop: CancellationToken,
}

/// Does what there is to do for imports until `stop` is cancelled, or another server has taken over. What is
/// under way then is given up, and the next server goes on with it. One server runs this once.
pub async fn run_imports(state: AppState, writer: Writer, cpu: Cpu, stop: CancellationToken) {
    let worker = Worker {
        db: state.db().clone(),
        writer,
        purse: Purse::new(state.collab().clone()),
        longest_step: LONGEST_STEP,
        cpu,
        stop,
    };
    worker.until_stopped().await;
}

impl Worker {
    pub(super) async fn until_stopped(&self) {
        // `None`: it was stopped.
        let _: Option<()> = self.stop.run_until_cancelled(Box::pin(self.run())).await;
    }

    async fn run(&self) {
        while let Err(error) = in_time(self.db.end_interrupted_uploads()).await {
            tracing::warn!(?error, "cannot end the imports that broke off yet");
            sleep(TRY_AGAIN).await;
        }
        let mut between = Between::default();
        loop {
            match self.turn(&mut between).await {
                Next::Look | Next::Pass => {}
                Next::Wait => sleep(TRY_AGAIN).await,
                Next::Never => return,
            }
        }
    }

    /// One step for the import whose turn it is.
    async fn turn(&self, between: &mut Between) -> Next {
        let going_on = between.turn.filter(|turn| between.goes_on(turn));
        let claimed = match going_on {
            Some(turn) => {
                let claiming = in_time(self.db.claim_same_import(&self.writer, turn.import));
                claiming.await
            }
            None => in_time(self.db.claim_import(&self.writer)).await,
        };
        match claimed {
            Ok(Some(job)) => {
                let id = job.import_id();
                if going_on.is_none() {
                    between.begin_turn(id);
                }
                // What another import has open would only take memory while this one has its turn.
                let own = between.kept.take().filter(|kept| kept.import == id);
                let memo = between.memos.entry(id).or_default();
                let begun = Instant::now();
                // On the heap: every kind of step is in it, and one of them runs.
                let (next, own) = Box::pin(self.work_on(&job, own, memo)).await;
                memo.longest_step = memo.longest_step.max(begun.elapsed());
                between.kept = own;
                if next != Next::Pass {
                    return next;
                }
                between.turn = None;
                Next::Look
            }
            Ok(None) if going_on.is_some() => {
                between.end_turn();
                Next::Look
            }
            Ok(None) => {
                *between = Between::default();
                // Only to look sooner: whether it was told or not says nothing.
                let _ = tokio::time::timeout(LOOK_AGAIN, self.db.imports_due()).await;
                Next::Look
            }
            Err(DbError::Internal(cause)) if cause.is::<Fenced>() => {
                tracing::error!("another server goes on with the imports");
                Next::Never
            }
            Err(error) => {
                tracing::warn!(?error, "cannot look for imports");
                Next::Wait
            }
        }
    }

    /// Does the next step of an import. Returns what it has open, if the step after that can use it.
    async fn work_on(
        &self,
        job: &ImportJob,
        kept: Option<Kept>,
        memo: &mut Memo,
    ) -> (Next, Option<Kept>) {
        // Whatever is computed for it ends with this, also when nobody waits for that any more.
        let end = kept
            .as_ref()
            .map_or_else(|| self.stop.child_token(), |kept| kept.end.clone());
        let guard = end.clone().drop_guard();
        let done = tokio::select! {
            done = self.step(job, kept, (memo, &end)) => done,
            () = self.is_over(job) => Err(Halt::Over),
        };
        match done {
            Ok(kept) => {
                self.purse.got_on();
                if kept.is_some() {
                    guard.disarm();
                }
                (Next::Look, kept)
            }
            Err(halt) => (self.settle(job, halt).await, None),
        }
    }

    /// Ready when somebody has cancelled the import, or deleted its workspace.
    async fn is_over(&self, job: &ImportJob) {
        loop {
            sleep(ASK_AGAIN).await;
            if let Ok(false) = in_time(self.db.is_import_due(job)).await {
                return;
            }
        }
    }

    /// Decides what an import comes to that cannot go on. Nothing about what is in it goes to the log.
    async fn settle(&self, job: &ImportJob, halt: Halt) -> Next {
        let id = job.import_id().0;
        let problem = match halt {
            Halt::Stopping | Halt::Over | Halt::MoreMemory => return Next::Look,
            Halt::NoMemory => return Next::Pass,
            Halt::Again => return Next::Wait,
            Halt::Problem(problem) => problem,
            // The clean-up has taken the files, because it took so long to store them.
            Halt::Database(DbError::Refused(Refusal::UPLOAD_ENDED)) => return Next::Wait,
            Halt::Database(DbError::Refused(refusal) | DbError::RefusedNamed { refusal, .. }) => {
                refused(refusal)
            }
            Halt::Database(error @ (DbError::Unavailable(_) | DbError::OutcomeUnknown(_))) => {
                tracing::warn!(import = %id, ?error, "an import waits for the database");
                return Next::Wait;
            }
            // Looking for the next one finds it out as well, and says so.
            Halt::Database(DbError::Internal(cause)) if cause.is::<Fenced>() => return Next::Look,
            Halt::Database(error @ (DbError::Internal(_) | DbError::Constraint { .. })) => {
                match in_time(self.db.is_import_due(job)).await {
                    // Its archive was deleted while it was read.
                    Ok(false) => return Next::Look,
                    Ok(true) => tracing::error!(import = %id, ?error, "an import has failed"),
                    Err(_unavailable) => return Next::Wait,
                }
                ImportProblem::Internal
            }
            Halt::Bug(error) => {
                tracing::error!(import = %id, ?error, "an import has failed");
                ImportProblem::Internal
            }
        };
        let ended = match job.stage {
            ImportStage::Listing { .. }
            | ImportStage::Reading { .. }
            | ImportStage::Running { .. } => in_time(self.db.fail_import(job, problem)).await,
            // It is over already, and trying the same for ever would not help.
            ImportStage::Linking { .. } | ImportStage::Clearing => {
                in_time(self.db.leave_it_at_that(job)).await
            }
        };
        match ended {
            Ok(Progress::Stored) => {
                tracing::info!(import = %id, problem = problem.as_str(), "an import has ended");
                Next::Look
            }
            Ok(Progress::Over) => Next::Look,
            Err(error) => {
                tracing::warn!(import = %id, ?error, "cannot end an import yet");
                Next::Wait
            }
        }
    }

    /// Does `work` with `state` where it keeps nobody waiting, and gives the state back. What the state holds stays as
    /// long as the work goes on, also if nobody waits for it any more.
    pub(super) async fn compute<S, T>(
        &self,
        mut state: S,
        work: impl FnOnce(&mut S) -> T + Send + 'static,
    ) -> Result<(S, T), CpuPanic>
    where
        S: Send + 'static,
        T: Send + 'static,
    {
        let done = self.cpu.run(Lane::Bulk, move || {
            let done = work(&mut state);
            (state, done)
        });
        done.await
    }
}

/// Why a page may not be made any more.
fn refused(refusal: Refusal) -> ImportProblem {
    if refusal.code == ApiErrorCode::QuotaExceeded {
        ImportProblem::NoRoom
    } else if refusal.code == ApiErrorCode::PayloadTooLarge {
        // The limits are lower than when it was analysed.
        ImportProblem::TooLarge
    } else {
        ImportProblem::PlaceLost
    }
}

/// Fails if the archive could not be read, whatever the parser has made of it.
pub(super) fn check(trouble: &Trouble) -> Result<(), Halt> {
    match trouble.take() {
        None => Ok(()),
        Some(Broken::Stopping) => Err(Halt::Stopping),
        Some(Broken::Database(error)) => Err(error.into()),
    }
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
