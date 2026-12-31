//! Search by meaning: a model on this server reads every page in the background, and what it makes of them is stored.
//!
//! | File          | What it does                                                               |
//! | ------------- | -------------------------------------------------------------------------- |
//! | `room.rs`     | sets memory aside, before the open pages get theirs                         |
//! | `opening.rs`  | opens the model                                                            |
//! | `queue.rs`    | which page is next: no clock and no database, only the rules               |
//! | `listen.rs`   | hears what is committed                                                    |
//! | `worker.rs`   | reads one page after the other                                             |
//! | `cache.rs`    | the numbers of pages that somebody has searched among                      |
//!
//! **Nothing leaves the server**, so this has nothing to do with `ZETTEL_AI` and the providers of language models.
//!
//! There is no list in the database of what waits. A page is stored with the version of it that was read, and whatever
//! has another version by now, or was read by another model, is read again. So a server can be killed at any moment: it
//! loses what it has computed of one page.
//!
//! Who may read a page is not known here. Whoever searches asks [`Meaning::passages`] for pages that their view of the
//! index has, and compares them by `ReadableView::nearest` alone.

mod cache;
mod listen;
mod opening;
mod queue;
mod room;
#[cfg(test)]
mod tests;
mod worker;

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use tokio::sync::Notify;
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_api::{PageId, WorkspaceId};
use zettel_db::{Db, DbError};
use zettel_embed::{Embed, NoVector};
use zettel_meaning::{PagePassages, QueryVector};

use crate::{Cpu, CpuPanic, Lane};
use cache::Cache;
use queue::{PATIENCE, Patience, Queue};

pub use opening::ModelSource;
pub use room::{MeaningPlan, MeaningRoom};

/// Search by meaning on this server. Clones share it.
#[derive(Debug, Clone)]
pub struct Meaning {
    shared: Arc<Shared>,
}

/// Why nothing is known of what somebody means. Whoever searches finds words all the same.
#[derive(Debug, thiserror::Error)]
pub enum NotUnderstood {
    #[error("the model is not open, or not yet")]
    NotReady,
    #[error(transparent)]
    Model(#[from] NoVector),
    #[error(transparent)]
    Cpu(#[from] CpuPanic),
}

#[derive(Debug)]
struct Shared {
    db: Db,
    cpu: Cpu,
    /// There once it is open.
    model: OnceLock<Arc<dyn Embed>>,
    cache: Cache,
    queue: Mutex<Queue>,
    /// Something was put into the queue.
    more: Notify,
    /// On a small machine the worker rests as long as it works.
    rests: bool,
    tasks: TaskTracker,
    stop: CancellationToken,
}

impl Shared {
    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn queue(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Meaning {
    /// Nothing happens before [`Meaning::begin`].
    #[must_use]
    pub fn new(db: Db, cpu: Cpu, room: &MeaningRoom) -> Self {
        let rests = std::thread::available_parallelism().is_ok_and(|cores| cores.get() < 4);
        Self::with(db, cpu, room, (PATIENCE, rests))
    }

    fn with(db: Db, cpu: Cpu, room: &MeaningRoom, (patience, rests): (Patience, bool)) -> Self {
        Self {
            shared: Arc::new(Shared {
                db,
                cpu,
                model: OnceLock::new(),
                cache: Cache::new(room.cache()),
                queue: Mutex::new(Queue::new(patience)),
                more: Notify::new(),
                rests,
                tasks: TaskTracker::new(),
                stop: CancellationToken::new(),
            }),
        }
    }

    /// Opens the model, and then has it read whatever it has not read. Call it once, when no other server writes any more.
    pub fn begin(&self, source: ModelSource) {
        let shared = Arc::clone(&self.shared);
        // From now on, so that nothing is missed between this and the first look at the database.
        let commits = shared.db.signals();
        let stop = shared.stop.clone();
        let read = async move {
            let model = opening::open(&shared.cpu, source).await;
            let Some(model) = model else { return };
            let model = Arc::clone(shared.model.get_or_init(|| model));
            tokio::join!(
                listen::listen(&shared, commits),
                worker::work(&shared, &model)
            );
        };
        self.shared.tasks.spawn(async move {
            // What it computes at the moment is lost, and nothing else.
            let _: Option<()> = stop.run_until_cancelled(read).await;
        });
    }

    /// Stops reading.
    pub async fn stop(&self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
        self.shared.tasks.wait().await;
    }

    /// What somebody looks for, for `ReadableView::nearest`. It waits for the piece of a page that is being read, and
    /// for whoever asked before, and goes before the next piece.
    ///
    /// # Errors
    ///
    /// Fails if there is no model, or it cannot read this.
    pub async fn query(&self, asked: String) -> Result<QueryVector, NotUnderstood> {
        let model = self.shared.model.get().ok_or(NotUnderstood::NotReady)?;
        let model = Arc::clone(model);
        let read = move || model.query(&asked);
        Ok(self.shared.cpu.run(Lane::Meaning, read).await??)
    }

    /// What is known of each of these pages, in this order. `None` for one that was not read yet.
    ///
    /// **Only for pages that somebody can read**, as `ReadableView::nearest` asks for them.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn passages(
        &self,
        workspace: WorkspaceId,
        pages: &[PageId],
    ) -> Result<Vec<Option<Arc<PagePassages>>>, DbError> {
        let Shared { db, cache, .. } = &*self.shared;
        let Some(model) = self.shared.model.get() else {
            return Ok(vec![None; pages.len()]);
        };
        let mut found = cache.get(workspace, pages);
        let missing = pages.iter().zip(&found);
        let missing = missing.filter(|(_, found)| found.is_none());
        let missing: Vec<PageId> = missing.map(|(page, _)| *page).collect();
        if missing.is_empty() {
            return Ok(found);
        }
        // Before the database is asked: what changes meanwhile is not kept as it was.
        let since = cache.now();
        let read = db.meanings(workspace, &missing, model.made_by()).await?;
        let read = read.pages.into_iter();
        let read = read.map(|(page, passages)| (page, Arc::new(passages)));
        let read: std::collections::HashMap<_, _> = read.collect();
        cache.keep(workspace, &read, since);
        for (page, found) in pages.iter().zip(&mut found) {
            if found.is_none() {
                *found = read.get(page).cloned();
            }
        }
        Ok(found)
    }

    /// Whether every workspace was compared with the database, and nothing waits.
    #[cfg(test)]
    fn is_settled(&self) -> bool {
        self.shared.queue().is_settled(now())
    }
}

/// The present, by the clock that tests stop.
fn now() -> Instant {
    Instant::now()
}
