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
//! Who may read a page is not known here. Whoever searches asks [`Scan::texts`] and [`Scan::comments`] for pages that their view of the index has,
//! and compares them by `ReadableView::nearest` alone.

mod cache;
mod listen;
mod opening;
mod queue;
mod room;
#[cfg(test)]
mod tests;
mod worker;

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use tokio::sync::{Notify, Semaphore};
use tokio::time::Instant;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use zettel_api::{PageId, UserId, WorkspaceId};
use zettel_db::meaning::Meanings;
use zettel_db::{Db, DbError};
use zettel_embed::{Embed, NoVector};
use zettel_index::Kept;
use zettel_meaning::{Kind, MadeBy, OfComments, OfText, Passages, QueryVector};

use crate::http::fair::{FairLine, Size};
use crate::http::turns::Room;
use crate::{Cpu, CpuPanic, Lane};
use cache::{Cache, Moment, Place};
use queue::{PATIENCE, Patience, Queue};

pub use opening::ModelSource;
pub use room::{MeaningPlan, MeaningRoom};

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
    #[error(transparent)]
    Model(#[from] NoVector),
    #[error(transparent)]
    Cpu(#[from] CpuPanic),
    #[error(transparent)]
    Database(#[from] DbError),
}

#[derive(Debug)]
struct Shared {
    db: Db,
    cpu: Cpu,
    /// There once it is open.
    model: OnceLock<Arc<dyn Embed>>,
    /// Set if it cannot be opened.
    is_off: OnceLock<()>,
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

impl Meaning {
    /// Nothing happens before [`Meaning::begin`].
    #[must_use]
    pub fn new(db: Db, cpu: Cpu, room: &MeaningRoom) -> Self {
        let rests = std::thread::available_parallelism().is_ok_and(|cores| cores.get() < 4);
        Self::with(db, cpu, room, (PATIENCE, rests))
    }

    fn with(db: Db, cpu: Cpu, room: &MeaningRoom, (patience, rests): (Patience, bool)) -> Self {
        // As it comes from the database, and once more as it is read.
        let kept = room.cache().saturating_sub(READINGS * READ_AT_ONCE * 2);
        Self {
            shared: Arc::new(Shared {
                db,
                cpu,
                model: OnceLock::new(),
                is_off: OnceLock::new(),
                texts: Cache::new(kept / 8 * 7),
                comments: Cache::new(kept / 8),
                asking: FairLine::new(ASKING),
                searches: AtomicU64::new(0),
                reading: Semaphore::new(READINGS),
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
            let Some(model) = model else {
                shared.is_off.get_or_init(|| ());
                return;
            };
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

    /// With a model that a test has made, and which has nothing to wait for. It reads from now on.
    #[must_use]
    pub fn for_tests(db: Db, cpu: Cpu, model: Arc<dyn Embed>) -> Self {
        let patience = Patience {
            quiet: std::time::Duration::ZERO,
            ..PATIENCE
        };
        let room = MeaningRoom::for_tests(64 << 20);
        let meaning = Self::with(db, cpu, &room, (patience, false));
        meaning.shared.model.get_or_init(|| Arc::clone(&model));
        meaning.begin(ModelSource::Ready(model));
        meaning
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

    /// Whether there never will be a model: it cannot be opened, and the log says why.
    #[must_use]
    pub fn is_off(&self) -> bool {
        self.shared.is_off.get().is_some()
    }

    /// How much of the texts of pages one search compares, and of what people say about them, in bytes as
    /// `Passages::memory` counts them: as much as stays in memory until the next search.
    #[must_use]
    pub fn compares(&self) -> (usize, usize) {
        (self.shared.texts.room(), self.shared.comments.room())
    }

    /// One search in a workspace, which goes through the pages that somebody can read.
    #[must_use]
    pub fn scan(&self, workspace: WorkspaceId) -> Scan<'_> {
        Scan {
            meaning: self,
            workspace,
            number: self.shared.searches.fetch_add(1, Ordering::Relaxed),
            texts: AtomicUsize::new(0),
            comments: AtomicUsize::new(0),
        }
    }

    /// What somebody looks for, for `ReadableView::nearest`. It waits for the piece of a page that is being read, and
    /// for whoever asked before, and goes before the next piece.
    ///
    /// # Errors
    ///
    /// Fails if there is no model, or it cannot read this, or if `asker` has too many questions.
    pub async fn query(&self, asker: UserId, asked: String) -> Result<QueryVector, NotUnderstood> {
        let model = self.shared.model.get().ok_or(NotUnderstood::NotReady)?;
        let model = Arc::clone(model);
        let place = self.shared.asking.turn(asker, LONGEST_WAIT).await;
        let place = place.map_err(|refused| {
            tracing::debug!(?refused, "somebody asks for much at once");
            NotUnderstood::TooMany
        })?;
        // Until it is computed, also if nobody waits for it any more.
        let read = move || {
            let read = model.query(&asked);
            drop(place);
            read
        };
        Ok(self.shared.cpu.run(Lane::Meaning, read).await??)
    }

    fn made_by(&self) -> Result<MadeBy, NotUnderstood> {
        let model = self.shared.model.get();
        Ok(model.ok_or(NotUnderstood::NotReady)?.made_by())
    }

    async fn decode<K: Kind>(
        &self,
        workspace: WorkspaceId,
        stored: Meanings<K>,
        made_by: MadeBy,
    ) -> Result<Decoded<K>, NotUnderstood> {
        let decode = move || Decoded::of(&stored, made_by);
        let decoded = self.shared.cpu.run(Lane::Search, decode).await?;
        if !decoded.damaged.is_empty() {
            self.make_anew(workspace, &decoded.damaged).await;
        }
        Ok(decoded)
    }

    /// What is stored of these is not what was written. Whoever searches gets the others, also if Postgres cannot take it away:
    /// what the model makes of the page is written over it.
    async fn make_anew(&self, workspace: WorkspaceId, pages: &[PageId]) {
        tracing::warn!(
            count = pages.len(),
            "what is stored of the meaning of some pages is damaged, and is made anew"
        );
        if let Err(error) = self.shared.db.forget_meanings(workspace, pages).await {
            tracing::warn!(?error, "what is damaged cannot be taken away");
        }
        self.shared.queue().edited(workspace, pages, now());
        self.shared.more.notify_one();
    }

    /// Whether every workspace was compared with the database, and nothing waits. The page that is being read at this moment
    /// is not known here.
    #[must_use]
    pub fn is_settled(&self) -> bool {
        self.shared.queue().is_settled(now())
    }
}

/// One search: what it asks for first is kept the longest.
#[derive(Debug)]
pub struct Scan<'a> {
    meaning: &'a Meaning,
    workspace: WorkspaceId,
    number: u64,
    /// How many pages it was told of.
    texts: AtomicUsize,
    comments: AtomicUsize,
}

impl Scan<'_> {
    fn place(&self, told: &AtomicUsize) -> Place {
        Place {
            search: self.number,
            at: told.load(Ordering::Relaxed),
        }
    }

    /// What is known of the texts of the first of these pages, in this order: of as many as there is room for, and of one at
    /// least. `None` for one that was not read yet.
    ///
    /// **Only for pages that somebody can read**, as `ReadableView::nearest` asks for them.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn texts(&self, pages: &[PageId]) -> Result<Vec<Kept<OfText>>, NotUnderstood> {
        let shared = &*self.meaning.shared;
        let made_by = self.meaning.made_by()?;
        let first = self.place(&self.texts);
        let sought = Sought::of(&shared.texts, self.workspace, (pages, first));
        let known = if sought.missing.is_empty() {
            sought.known()
        } else {
            let _reading = shared.reading.acquire().await.ok();
            // Before the database is asked: what changes meanwhile is not kept as it was.
            let since = shared.texts.now();
            let asked = sought.pages();
            let stored = shared
                .db
                .text_meanings(self.workspace, &asked, made_by, READ_AT_ONCE);
            let decoded = self.meaning.decode(self.workspace, stored.await?, made_by);
            sought.fill(&shared.texts, decoded.await?, since)
        };
        self.texts.fetch_add(known.len(), Ordering::Relaxed);
        Ok(known)
    }

    /// The same of what people say about them. **Only for somebody who is told that**: these numbers have a cache and a
    /// statement of their own, so that nobody else is slower for them.
    ///
    /// # Errors
    ///
    /// Fails if the database does.
    pub async fn comments(&self, pages: &[PageId]) -> Result<Vec<Kept<OfComments>>, NotUnderstood> {
        let shared = &*self.meaning.shared;
        let made_by = self.meaning.made_by()?;
        let first = self.place(&self.comments);
        let sought = Sought::of(&shared.comments, self.workspace, (pages, first));
        let known = if sought.missing.is_empty() {
            sought.known()
        } else {
            let _reading = shared.reading.acquire().await.ok();
            // Before the database is asked: what changes meanwhile is not kept as it was.
            let since = shared.comments.now();
            let asked = sought.pages();
            let stored = shared
                .db
                .comment_meanings(self.workspace, &asked, made_by, READ_AT_ONCE);
            let decoded = self.meaning.decode(self.workspace, stored.await?, made_by);
            sought.fill(&shared.comments, decoded.await?, since)
        };
        self.comments.fetch_add(known.len(), Ordering::Relaxed);
        Ok(known)
    }
}

/// Pages, with what is known of them. `None`: the database has to be asked.
struct Sought<K> {
    workspace: WorkspaceId,
    first: Place,
    known: Vec<Option<Kept<K>>>,
    /// Those of which it has to be asked, each with its place in `known`.
    missing: Vec<(usize, PageId)>,
}

impl<K: Kind> Sought<K> {
    fn of(cache: &Cache<K>, workspace: WorkspaceId, (pages, first): (&[PageId], Place)) -> Self {
        let known = cache.get(workspace, pages, first);
        let missing = pages.iter().zip(&known).enumerate();
        let missing = missing.filter(|(_, (_, known))| known.is_none());
        Self {
            workspace,
            first,
            missing: missing.map(|(at, (page, _))| (at, *page)).collect(),
            known,
        }
    }

    fn pages(&self) -> Vec<PageId> {
        self.missing.iter().map(|(_, page)| *page).collect()
    }

    fn known(self) -> Vec<Kept<K>> {
        self.known.into_iter().map(Option::flatten).collect()
    }

    /// What is known now, up to the first page that there was no room for.
    fn fill(mut self, cache: &Cache<K>, mut read: Decoded<K>, since: Moment) -> Vec<Kept<K>> {
        if let Some((first_left, _)) = self.missing.get(read.asked) {
            self.known.truncate(*first_left);
        }
        let mut new = Vec::new();
        for (at, page) in self.missing.iter().take(read.asked) {
            let passages = read.pages.remove(page);
            if let Some(known) = self.known.get_mut(*at) {
                *known = Some(passages.clone());
            }
            new.push((*page, self.first.after(*at), passages));
        }
        cache.keep(self.workspace, new, since);
        self.known()
    }
}

/// What the database has said.
struct Decoded<K> {
    /// Of how many pages.
    asked: usize,
    pages: HashMap<PageId, Arc<Passages<K>>>,
    /// What is stored of these is not what was written.
    damaged: Vec<PageId>,
}

impl<K: Kind> Decoded<K> {
    fn of(stored: &Meanings<K>, made_by: MadeBy) -> Self {
        let (mut pages, mut damaged) = (HashMap::new(), Vec::new());
        for (page, stored) in &stored.pages {
            match stored.read(made_by) {
                Ok(passages) => pages.extend(passages.map(|it| (*page, Arc::new(it)))),
                Err(_damaged) => damaged.push(*page),
            }
        }
        Self {
            asked: stored.asked,
            pages,
            damaged,
        }
    }
}

/// The present, by the clock that tests stop.
fn now() -> Instant {
    Instant::now()
}
