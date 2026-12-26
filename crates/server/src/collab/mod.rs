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
mod memory;
mod outbox;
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
mod watch;

pub use store::{BodyStore, Stored, WriterDb};

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{Notify, oneshot};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{BodyPoint, StorageState, UserId};
use zettel_collab::{CloseReason, EditRefused, Plan, Policy, Settings, StoredBody, StoredUpdate};
use zettel_db::Db;
use zettel_db::body::BodyRef;
use zettel_doc::engine::{self, MessageLimits, Stored as EngineStored};
use zettel_doc::schema::engine_config;

use crate::{AppState, Cpu, CpuPanic, Lane, Memory};
use budgets::Budgets;
use course::{Helm, Phase};
use memory::{FOR_SAVES, Payer, Pools, Purpose};
use registry::Registry;
use room::ToRoom;
use saver::Saver;
use socket::PagePace;
use watch::Watchers;

/// How long rooms have to save what they took when the server stops.
const LAST_SAVES: Duration = Duration::from_secs(6);
/// And to say goodbye after that, without having saved it.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// How much more a document usually takes in memory than in the database. If it turns out to be more, the page is read
/// twice. Too much would keep others waiting for a moment.
const USUALLY: usize = 8;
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
    policy: Policy,
    pace: PagePace,
    /// How many there may be.
    sockets: usize,
}

impl Setup {
    fn new(memory: Memory) -> Self {
        Self {
            memory,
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
    watchers: Watchers,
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

    fn with(store: impl BodyStore, cpu: Cpu, setup: Setup) -> Self {
        let Setup {
            memory,
            policy,
            pace,
            sockets,
        } = setup;
        let pools = Pools::new(memory);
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
            pools,
            watchers: Watchers::default(),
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

    /// Changes a page as the server, for a request of `author`, who was allowed to. The answer is the version
    /// with that change, once it is stored. The plan says how large it is: while the page is read again, it
    /// waits, and counts against what the author may have waiting.
    ///
    /// # Errors
    ///
    /// See [`EditRefused`]. The page is then as if nobody had asked. After
    /// [`Busy`](EditRefused::Busy), asking again in a moment helps.
    pub async fn edit(
        &self,
        body: BodyRef,
        author: UserId,
        plan: Plan,
    ) -> Result<BodyPoint, EditRefused> {
        let Some(rooms) = &self.rooms else {
            return Err(EditRefused::Ended(CloseReason::Restarting));
        };
        let seat = rooms.seat(body, Some(author)).map_err(EditRefused::Ended)?;
        seat.opened().await.map_err(EditRefused::Ended)?;
        let payer = Payer {
            workspace: body.workspace_id(),
            account: Some(author),
        };
        let on_the_way = rooms.claim_moving(payer, plan.bytes(), FOR_SAVES).await;
        // If that is more than a page may have, the room refuses it.
        let bytes = (plan.bytes() * USUALLY).min(rooms.pools.most_of_page());
        let in_page = rooms.claim(payer, Purpose::Write, bytes).await;
        let (Ok(on_the_way), Ok(in_page)) = (on_the_way, in_page) else {
            return Err(EditRefused::Busy);
        };
        let (reply, answer) = oneshot::channel();
        let edit = ToRoom::Edit {
            plan,
            author,
            loads: vec![on_the_way, in_page],
            reply,
        };
        seat.send(edit).await.map_err(EditRefused::Ended)?;
        let answer = answer.await;
        answer.unwrap_or_else(|_gone| Err(EditRefused::Ended(seat.end())))
    }

    /// Whether anything can be saved at the moment. While it cannot, rooms take edits and tell everybody that
    /// they are not saved.
    pub fn set_storage(&self, storage: StorageState) {
        if let Some(rooms) = &self.rooms {
            rooms.helm.set_storage(storage);
        }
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
fn stored_bytes(content: &StoredBody) -> usize {
    let log = content.log.iter().map(|entry| entry.as_bytes().len());
    let snapshot = content.snapshot.as_ref().map_or(0, |bytes| bytes.len());
    snapshot + log.sum::<usize>()
}

/// The memory that a page takes once it is loaded.
fn weigh_stored(content: &StoredBody) -> usize {
    let stored = EngineStored {
        snapshot: content.snapshot.as_deref(),
        log: content.log.iter().map(StoredUpdate::as_bytes).collect(),
    };
    // What cannot be read is not loaded either.
    let weight = engine::weigh_stored(&stored);
    weight.unwrap_or_else(|| stored_bytes(content) * USUALLY)
}

/// What something with a page in it takes, by `of`. A large one is looked through on another thread.
async fn weigh<T: Send + 'static, W: Send + 'static>(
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
