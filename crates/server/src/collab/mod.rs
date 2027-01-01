//! Pages that people have open, and edit together.
//!
//! What a room decides is in `zettel-collab`, which does no I/O. This is what is around it: the sockets, the
//! database, the clock and the threads.
//!
//! ```text
//! socket/ ──frames──▶ room/ ──"ready"──▶ saver/ ──many pages, one transaction──▶ BodyStore
//!    ▲                 │  ▲                 │
//!    └────outbox.rs────┘  └──how it ended───┘
//! ```
//!
//! - Each socket is one task, and so is each room. They talk through queues with an end: a room never waits
//!   for a socket, and a socket that sends too much waits for its room.
//! - `registry.rs` says which rooms are open. A room stays while somebody has a seat in it.
//! - `watch/` tells sockets that access may have changed, and looks for all of them what they may do now.
//! - `memory/` counts what all of that takes, and has empty rooms go when others need it.
//! - `budgets.rs` has every other limit over more than one room, and the order in which they are waited for.
//! - `settle.rs`, `restart.rs` and `sweep.rs` do what nobody waits for.

mod budgets;
mod course;
mod damage;
mod marks;
mod memory;
mod outbox;
mod page;
mod registry;
mod restart;
mod room;
mod saver;
mod settle;
mod socket;
mod store;
mod sweep;
#[cfg(test)]
mod tests;
mod unread;
mod versions;
mod watch;

pub(crate) use damage::damage_of;
pub(crate) use memory::{ForContent, Job, Jobs};
pub(crate) use page::{AlonePage, ChangeMemory, OpenPage, Way};
pub(crate) use room::TimeAlone;
pub(crate) use settle::load;
pub use store::{BodyStore, Stored, WriterDb};
pub use versions::VersionTurn;

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Notify;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::StorageState;
use zettel_collab::{CloseReason, Policy, Settings, StoredBody, StoredUpdate};
use zettel_db::Db;
use zettel_db::body::BodyRef;
use zettel_doc::engine::{self, MessageLimits, Stored as EngineStored};
use zettel_doc::schema::engine_config;

use crate::{AppState, Cpu, CpuPanic, Lane, MeaningPlan, Memory};
use budgets::Budgets;
use course::{Helm, Phase};
pub use memory::Beside;
use memory::Pools;
use registry::Registry;
use saver::Saver;
use socket::PagePace;
use versions::VersionTurns;
use watch::Watchers;

/// How long rooms have to save what they took when the server stops.
const LAST_SAVES: Duration = Duration::from_secs(6);
/// And to say goodbye after that, without having saved it.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// How much more a document usually takes in memory than in the database. If it turns out to be more, the page is read
/// twice. Too much would keep others waiting for a moment.
pub(crate) const USUALLY: usize = 8;
/// What takes no time to look through.
const SMALL: usize = 64 << 10;

/// The open pages of this server. Clones share them.
#[derive(Debug, Clone)]
pub struct Collab {
    /// `None` for a server that may not write bodies. Nobody can open a page there, and everything else
    /// works.
    rooms: Option<Arc<Rooms>>,
    cpu: Cpu,
}

/// The numbers that rooms run with. Tests have others.
#[derive(Debug)]
struct Setup {
    memory: Memory,
    /// What is taken of it for something else: see [`Pools::new`].
    beside: usize,
    policy: Policy,
    pace: PagePace,
    /// How many there may be.
    sockets: usize,
}

impl Setup {
    fn new(memory: Memory) -> Self {
        Self {
            memory,
            beside: 0,
            policy: Policy::default(),
            pace: PagePace::default(),
            sockets: budgets::SOCKETS,
        }
    }
}

/// What rooms, sockets and the work in the background share.
#[derive(Debug)]
struct Rooms {
    store: Arc<dyn BodyStore>,
    cpu: Cpu,
    settings: Settings,
    pace: PagePace,
    helm: Arc<Helm>,
    registry: Registry,
    saver: Arc<Saver>,
    budgets: Budgets,
    pools: Pools,
    beside: Beside,
    watchers: Watchers,
    versions: VersionTurns,
    /// A room had to go before everything was made of its page.
    left_behind: Notify,
    /// One task for each room.
    tasks: TaskTracker,
    background: TaskTracker,
    /// Ends the work in the background.
    stop: CancellationToken,
}

impl Collab {
    /// Rooms that save in `store`, compute on `cpu`, and take their part of `memory`. Call it inside a runtime:
    /// saving, and what a server before this one has left undone, begins at once.
    #[must_use]
    pub fn new(store: impl BodyStore, cpu: Cpu, memory: Memory) -> Self {
        Self::with(store, cpu, Setup::new(memory))
    }

    /// The same beside the model behind search by meaning.
    #[must_use]
    pub fn beside_meaning(
        store: impl BodyStore,
        cpu: Cpu,
        memory: Memory,
        plan: &MeaningPlan,
    ) -> Self {
        let setup = Setup {
            beside: plan.memory(),
            ..Setup::new(memory)
        };
        Self::with(store, cpu, setup)
    }

    fn with(store: impl BodyStore, cpu: Cpu, setup: Setup) -> Self {
        let Setup {
            memory,
            beside,
            policy,
            pace,
            sockets,
        } = setup;
        let pools = Pools::new(memory, beside);
        let rooms = Arc::new(Rooms {
            store: Arc::new(store),
            cpu: cpu.clone(),
            settings: Settings {
                policy,
                document: engine_config(),
                messages: MessageLimits::default(),
            },
            pace,
            helm: Arc::default(),
            registry: Registry::default(),
            saver: Arc::default(),
            budgets: Budgets::new(pools.moving.clone(), sockets),
            beside: pools.beside(memory),
            pools,
            watchers: Watchers::default(),
            versions: VersionTurns::default(),
            left_behind: Notify::new(),
            tasks: TaskTracker::new(),
            background: TaskTracker::new(),
            stop: CancellationToken::new(),
        });
        let saving = Arc::clone(&rooms.saver).run(
            Arc::clone(&rooms.store),
            Arc::clone(&rooms.helm),
            rooms.stop.clone(),
        );
        rooms.background.spawn(saving);
        let sweeping = sweep::run(Arc::clone(&rooms), rooms.stop.clone());
        rooms.background.spawn(sweeping);
        Self {
            rooms: Some(rooms),
            cpu,
        }
    }

    /// What search by meaning takes of the memory, for whoever changes that.
    #[must_use]
    pub fn beside(&self) -> Beside {
        let rooms = self.rooms.as_ref();
        rooms.map_or_else(Beside::nothing, |rooms| rooms.beside.clone())
    }

    /// No rooms at all.
    #[must_use]
    pub fn closed(cpu: Cpu) -> Self {
        Self { rooms: None, cpu }
    }

    /// Where the pages are saved, if they can be opened here.
    #[must_use]
    pub fn store(&self) -> Option<&Arc<dyn BodyStore>> {
        self.rooms.as_ref().map(|rooms| &rooms.store)
    }

    /// Waits until nobody else keeps a version of this page. `None` on a server where nobody writes.
    pub(crate) async fn version_turn(&self, body: BodyRef) -> Option<VersionTurn> {
        let rooms = self.rooms.as_ref()?;
        Some(rooms.versions.of(body).await)
    }

    #[must_use]
    pub fn cpu(&self) -> &Cpu {
        &self.cpu
    }

    /// Lets the sockets of pages hear what is committed in `db`. A server does this once.
    pub(crate) fn follow(&self, db: &Db) {
        if let Some(rooms) = &self.rooms {
            let watchers = rooms.watchers.clone();
            db.listen(move |commit| watchers.hear(commit));
            let every = rooms.pace.open.check;
            let looking = watch::run(
                rooms.watchers.clone(),
                db.clone(),
                every,
                rooms.stop.clone(),
            );
            rooms.background.spawn(looking);
        }
    }

    /// Whether anything can be saved at the moment. While it cannot, rooms take edits and tell everybody that
    /// they are not saved.
    pub fn set_storage(&self, storage: StorageState) {
        if let Some(rooms) = &self.rooms {
            rooms.helm.set_storage(storage);
        }
    }

    /// Whether this server holds its lock on the database as far as it knows: it asks every few seconds, on a connection
    /// that is for nothing else. Without rooms there is nothing that knows it.
    pub(crate) fn storage(&self) -> StorageState {
        let rooms = self.rooms.as_ref();
        rooms.map_or(StorageState::Degraded, |rooms| rooms.helm.course().storage)
    }

    /// Another server writes in this database now, so this one closes all pages. Their browsers come back to
    /// the other one.
    pub fn give_way(&self) {
        if let Some(rooms) = &self.rooms {
            rooms.helm.end(CloseReason::Restarting);
        }
    }

    /// Ready when that has happened, also if a save has found it out. The server has to stop then.
    pub async fn replaced(&self) {
        let Some(rooms) = &self.rooms else {
            return std::future::pending().await;
        };
        let mut course = rooms.helm.follow();
        let is_replaced = Phase::Over(CloseReason::Restarting);
        // An error would mean that the other end is gone, and `rooms` has it.
        let _ = course.wait_for(|course| course.phase == is_replaced).await;
    }

    /// Saves everything that was taken, tells everybody on a page that the server stops, and ends the work in
    /// the background. What cannot be saved in time stays in the browsers, which were not told that it is.
    pub async fn stop(&self) {
        let Some(rooms) = &self.rooms else {
            return;
        };
        rooms.helm.stop();
        rooms.tasks.close();
        if timeout(LAST_SAVES, rooms.tasks.wait()).await.is_err() {
            tracing::error!("not everything could be saved before the server stops");
            rooms.helm.end(CloseReason::Stopping);
            // They end at once, unless one has a fault.
            let _ = timeout(LAST_WORDS, rooms.tasks.wait()).await;
        }
        rooms.stop.cancel();
        rooms.background.close();
        rooms.background.wait().await;
    }
}

impl Rooms {
    /// Ready when nobody new is let in, with the reason for them.
    async fn closing(&self) -> CloseReason {
        let mut course = self.helm.follow();
        let phase = course.wait_for(|course| course.phase != Phase::Open).await;
        match phase.map(|course| course.phase) {
            Ok(Phase::Over(why)) => why,
            // An error would mean that the other end is gone, and it is in here.
            Ok(Phase::Stopping | Phase::Open) | Err(_) => CloseReason::Stopping,
        }
    }
}

/// The time, as a room takes it. A test can stop it.
fn now() -> Instant {
    tokio::time::Instant::now().into_std()
}

/// Never ready without a time.
async fn sleep_until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at.into()).await,
        None => std::future::pending().await,
    }
}

/// What a page takes in the database.
pub(crate) fn stored_bytes(content: &StoredBody) -> usize {
    let log = content.log.iter().map(|entry| entry.as_bytes().len());
    let snapshot = content.snapshot.as_ref().map_or(0, |bytes| bytes.len());
    snapshot + log.sum::<usize>()
}

/// The memory that a page takes once it is loaded.
pub(crate) fn weigh_stored(content: &StoredBody) -> usize {
    let stored = EngineStored {
        snapshot: content.snapshot.as_deref(),
        log: content.log.iter().map(StoredUpdate::as_bytes).collect(),
    };
    // What cannot be read is not loaded either.
    let weight = engine::weigh_stored(&stored);
    weight.unwrap_or_else(|| stored_bytes(content) * USUALLY)
}

/// What something with a page in it takes, by `of`. A large one is looked through on another thread.
pub(crate) async fn weigh<T: Send + 'static, W: Send + 'static>(
    cpu: &Cpu,
    lane: Lane,
    page: T,
    bytes: usize,
    of: impl FnOnce(&T) -> W + Send + 'static,
) -> Result<(T, W), CpuPanic> {
    if bytes <= SMALL {
        let weight = of(&page);
        return Ok((page, weight));
    }
    let look = move || {
        let weight = of(&page);
        (page, weight)
    };
    cpu.run(lane, look).await
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(socket::open_page_socket))
}
