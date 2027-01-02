//! Search by meaning: a model reads every page in the background, and what it makes of them is stored.
//!
//! | File          | What it does                                                               |
//! | ------------- | -------------------------------------------------------------------------- |
//! | `room.rs`     | sets memory aside, before the open pages get theirs                        |
//! | `chosen.rs`   | has the model read that an admin of the server has chosen                  |
//! | `readers.rs`  | which model answers for a workspace while another one reads it anew        |
//! | `reader.rs`   | a model that reads, wherever it is                                         |
//! | `opening.rs`  | opens the one that comes with the server                                   |
//! | `remote.rs`   | asks one that somebody else runs                                           |
//! | `trial.rs`    | finds out whether such a one is of use, and how near is near for it        |
//! | `trying.rs`   | asks a model what a trial has to know of it                                |
//! | `known.rs`    | what well-known models want in front of a text                             |
//! | `sample.rs`   | a fixed text, by which another model under the same name is noticed        |
//! | `queue.rs`    | which page is next: no clock and no database, only the rules               |
//! | `listen.rs`   | hears what is committed                                                    |
//! | `worker.rs`   | reads one page after the other                                             |
//! | `begun.rs`    | what is known of a page that could not be read to its end                  |
//! | `cache.rs`    | the numbers of pages that somebody has searched among                      |
//! | `routes.rs`   | what an admin of the server chooses, and what everybody can read about it  |
//! | `scan.rs`     | gets them for one search                                                   |
//!
//! **With the model that comes with the server nothing leaves it**, so that one has nothing to do with `ZETTEL_AI` and the
//! providers of language models. An admin of the server can choose another one, over a connection of the assistant. Then the
//! text of all pages goes to that address, but for those in spaces that are closed to the assistant, and so does whatever
//! somebody searches for.
//!
//! There is no list in the database of what waits. A page is stored with the version of it that was read, and whatever
//! has another version by now, or was read by another model, is read again. So a server can be killed at any moment: it
//! loses what it has computed of one page.
//!
//! Who may read a page is not known here. Whoever searches asks [`Scan::texts`] and [`Scan::comments`] for pages that their view of the index has,
//! and compares them by `ReadableView::nearest` alone.

mod begun;
mod cache;
mod chosen;
#[cfg(test)]
mod chosen_tests;
mod known;
mod listen;
mod opening;
mod queue;
mod reader;
mod readers;
mod remote;
mod room;
mod routes;
mod sample;
mod scan;
#[cfg(test)]
mod tests;
mod trial;
mod trying;
mod worker;

use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{Notify, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_api::{UserId, WorkspaceId};
use zettel_db::meaning::{ReadSpaces, Standing};
use zettel_db::{Db, DbError};
use zettel_embed::{Embed, NoVector};
use zettel_meaning::{MadeBy, OfComments, OfText, Passages, QueryVector};

use crate::assistant::way::WaysForPages;
use crate::collab::Beside;
use crate::http::fair::{FairLine, Size};
use crate::http::turns::Room;
use crate::{Config, Cpu, CpuPanic};
use cache::Cache;
use chosen::Sources;
use opening::ModelSource;
use queue::{PATIENCE, Patience, Queue};
use reader::{Here, Reader};
use readers::{Answering, Readers, State};
use room::MeaningMemory;
use trial::Trials;

pub(crate) use routes::routes;

pub use remote::Stuck;
pub use room::MeaningPlan;
pub use scan::Scan;
pub use trial::{Fit, Fits, Outcome, Trial, Unfit, Wish};

/// Whoever asks gives up long before.
const LONGEST_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
/// How many get numbers from the database at the same time, and how much each, in bytes. There is more in the next part.
const READINGS: usize = 2;
const READ_AT_ONCE: usize = 1 << 20;

/// Whoever asks what something means. There is one place for the model, where all come one after the other, and each person
/// is there once at most: so somebody with many questions keeps nobody waiting for longer than one of them takes.
const ASKING: Size = Size {
    in_all: Room {
        running: 16,
        waiting: 200,
    },
    for_each: Room {
        running: 1,
        waiting: 8,
    },
    around: &[],
    crowd: 200,
};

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
    #[error("this person asks for too much at once")]
    TooMany,
    /// It did not answer a moment ago, and is left alone for a while.
    #[error("the model of somebody else does not answer")]
    Away,
    /// An admin of the server has turned to another one a moment ago.
    #[error("nothing goes to this model any more")]
    NotWanted,
    #[error(transparent)]
    Stuck(#[from] Stuck),
    #[error(transparent)]
    Model(#[from] NoVector),
    #[error(transparent)]
    Cpu(#[from] CpuPanic),
    #[error(transparent)]
    Database(#[from] DbError),
}

/// What somebody looks for, as the model that answers for their workspace understands it.
#[derive(Debug)]
pub struct Asked {
    pub vector: QueryVector,
    /// Only what was made by the same model can be compared with it.
    pub made_by: MadeBy,
    /// The least cosine of a page that says something similar.
    pub least: f32,
    /// Which pages this model has read.
    pub spaces: ReadSpaces,
    /// Another model is reading everything anew, and this one knows the pages as they were.
    pub is_of_before: bool,
}

#[derive(Debug)]
struct Shared {
    db: Db,
    cpu: Cpu,
    sources: Sources,
    readers: Readers,
    trials: Trials,
    texts: Cache<OfText>,
    comments: Cache<OfComments>,
    asking: FairLine<UserId>,
    /// How many searches there were.
    searches: AtomicU64,
    /// Whoever gets numbers from the database: what is on its way is memory, too.
    reading: Semaphore,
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

/// What is left of the memory for the numbers of pages without those that are on their way: as they come from the database, and
/// once more as they are read.
fn kept(cache: usize) -> usize {
    cache.saturating_sub(READINGS * READ_AT_ONCE * 2)
}

/// And of that for the texts of pages.
fn of_texts(cache: usize) -> usize {
    kept(cache) / 8 * 7
}

impl Shared {
    fn new(db: Db, cpu: Cpu, sources: Sources, (patience, rests): (Patience, bool)) -> Self {
        Self {
            db,
            cpu,
            sources,
            readers: Readers::default(),
            trials: Trials::default(),
            texts: Cache::new(0),
            comments: Cache::new(0),
            asking: FairLine::new(ASKING),
            searches: AtomicU64::new(0),
            reading: Semaphore::new(READINGS),
            queue: Mutex::new(Queue::new(patience)),
            more: Notify::new(),
            rests,
            tasks: TaskTracker::new(),
            stop: CancellationToken::new(),
        }
    }

    /// There is so much for the numbers of pages from now on, in bytes.
    fn make_room(&self, cache: usize) {
        self.texts.resize(of_texts(cache));
        self.comments.resize(kept(cache) / 8);
    }

    /// How many pages of three pieces one search compares when a model of somebody else reads, which gives so many numbers.
    fn pages_compared(&self, size: zettel_meaning::Size) -> usize {
        let cache = self.sources.memory.room(false).cache();
        cache::room(of_texts(cache)) / Passages::<OfText>::memory_of(3, size)
    }

    fn forget_all(&self) {
        self.texts.clear();
        self.comments.clear();
    }
}

impl Meaning {
    /// Has a model read whatever it has not read, as the settings and an admin of the server say. `None` if it is turned off.
    /// Call it once, when no other server writes any more.
    #[must_use]
    pub fn begin(
        (db, cpu): (&Db, &Cpu),
        config: &Config,
        plan: MeaningPlan,
        beside: Beside,
    ) -> Option<Self> {
        let MeaningPlan::On { memory, folder } = plan else {
            return None;
        };
        let sources = Sources {
            built_in: folder.map_or(ModelSource::Nowhere, ModelSource::Folder),
            ways: WaysForPages::of(config),
            memory: MeaningMemory::Of(memory),
            beside,
        };
        let rests = std::thread::available_parallelism().is_ok_and(|cores| cores.get() < 4);
        let shared = Shared::new(db.clone(), cpu.clone(), sources, (PATIENCE, rests));
        Some(Self::run(shared))
    }

    fn run(shared: Shared) -> Self {
        let shared = Arc::new(shared);
        let meaning = Self {
            shared: Arc::clone(&shared),
        };
        // From now on, so that nothing is missed between this and the first look at the database.
        let commits = shared.db.signals();
        let stop = shared.stop.clone();
        let tasks = shared.tasks.clone();
        tasks.spawn(async move {
            let read = async {
                tokio::join!(listen::listen(&shared, commits), chosen::follow(&shared));
            };
            // What it computes at the moment is lost, and nothing else.
            let _: Option<()> = stop.run_until_cancelled(read).await;
        });
        meaning
    }

    /// With a model that a test has made in the place of the one that comes with the server, and which has nothing to wait for.
    #[must_use]
    pub fn for_tests(db: Db, cpu: Cpu, model: Arc<dyn Embed>) -> Self {
        Self::for_tests_with(db, cpu, model, &Config::for_tests())
    }

    /// The same where an admin of the server can choose another one, if `config` allows that.
    #[must_use]
    pub fn for_tests_with(db: Db, cpu: Cpu, model: Arc<dyn Embed>, config: &Config) -> Self {
        let patience = Patience {
            quiet: std::time::Duration::ZERO,
            ..PATIENCE
        };
        let sources = Sources {
            built_in: ModelSource::Ready(Arc::clone(&model)),
            ways: WaysForPages::of(config),
            memory: MeaningMemory::Fixed(64 << 20),
            beside: Beside::nothing(),
        };
        let shared = Shared::new(db, cpu.clone(), sources, (patience, false));
        // Nobody has to wait until it is open.
        let rests = false;
        let now = Reader::Here(Here { model, cpu, rests });
        let standing = Standing::new(now.made_by(), Vec::new(), []);
        let readers = vec![now];
        shared.readers.set(State::Reads { standing, readers });
        Self::run(shared)
    }

    /// With no model on this server, which an admin of the server can change.
    #[must_use]
    pub fn without_a_model(db: Db, cpu: Cpu, config: &Config) -> Self {
        let sources = Sources {
            built_in: ModelSource::Nowhere,
            ways: WaysForPages::of(config),
            memory: MeaningMemory::Fixed(64 << 20),
            beside: Beside::nothing(),
        };
        let shared = Shared::new(db, cpu, sources, (PATIENCE, false));
        shared.readers.set(State::Off);
        Self::run(shared)
    }

    /// An admin of the server has chosen another model, or the way to it is another one: reads anew what was chosen.
    /// The model is asked nothing before the database has been asked, so nothing depends on when this comes.
    pub(crate) fn choose_again(&self) {
        self.shared.readers.again.notify_one();
    }

    /// Somebody is about to search in this workspace: has a model in memory that is taken out of it when nobody uses it.
    pub(crate) fn wake(&self, workspace: WorkspaceId) {
        let answering = self.shared.readers.answering(workspace);
        if let Ok(Reader::Theirs(theirs)) = answering.map(|it| it.reader) {
            theirs.wake();
        }
    }

    /// Compares a workspace with the database now, and not some time in the next hour: for whoever has changed something behind the
    /// back of the server.
    pub fn look_again(&self, workspace: WorkspaceId) {
        self.shared.queue().compare(workspace, now());
        self.shared.more.notify_one();
    }

    /// Stops reading.
    pub async fn stop(&self) {
        self.shared.stop.cancel();
        self.shared.tasks.close();
        self.shared.tasks.wait().await;
    }

    /// Whether there is no model: that of the server cannot be opened, as the log says, and nobody has chosen another one.
    #[must_use]
    pub fn is_off(&self) -> bool {
        self.shared.readers.is_off()
    }

    /// How much of the texts of pages one search compares, and of what people say about them, in bytes as
    /// `Passages::memory` counts them: as much as stays in memory until the next search.
    #[must_use]
    pub fn compares(&self) -> (usize, usize) {
        (self.shared.texts.room(), self.shared.comments.room())
    }

    /// One search in a workspace, which goes through the pages that somebody can read. `made_by` is that of the question.
    #[must_use]
    pub fn scan(&self, workspace: WorkspaceId, made_by: MadeBy) -> Scan<'_> {
        Scan {
            meaning: self,
            workspace,
            made_by,
            number: self.shared.searches.fetch_add(1, Ordering::Relaxed),
            texts: AtomicUsize::new(0),
            comments: AtomicUsize::new(0),
        }
    }

    /// What somebody looks for in a workspace, for `ReadableView::nearest`. It waits for the piece of a page that is being
    /// read, and for whoever asked before, and goes before the next piece.
    ///
    /// # Errors
    ///
    /// Fails if there is no model, or it cannot read this, or if `asker` has too many questions.
    pub async fn query(
        &self,
        asker: UserId,
        workspace: WorkspaceId,
        asked: String,
    ) -> Result<Asked, NotUnderstood> {
        let answering = self.shared.readers.answering(workspace)?;
        let Answering { reader, is_before } = answering;
        let place = self.shared.asking.turn(asker, LONGEST_WAIT).await;
        let place = place.map_err(|refused| {
            tracing::debug!(?refused, "somebody asks for much at once");
            NotUnderstood::TooMany
        })?;
        Ok(Asked {
            vector: self.ask(&reader, asked, place).await?,
            made_by: reader.made_by(),
            least: reader.least(),
            spaces: reader.spaces(),
            is_of_before: is_before,
        })
    }

    async fn ask(
        &self,
        reader: &Reader,
        asked: String,
        place: impl Send + 'static,
    ) -> Result<QueryVector, NotUnderstood> {
        let vector = reader.query(asked, place).await;
        if matches!(vector, Err(NotUnderstood::NotWanted)) {
            // Nobody here has heard of it.
            self.choose_again();
        }
        vector
    }

    /// Whether every workspace was compared with the database, and nothing waits. The page that is being read at this moment
    /// is not known here.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.shared.queue().is_settled(now())
    }
}

/// The present, by the clock that tests stop.
fn now() -> Instant {
    Instant::now()
}
