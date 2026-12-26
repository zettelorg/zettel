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
//! - `watch.rs` tells sockets that access may have changed, and `access.rs` looks.
//! - `budgets.rs` has every limit over more than one room.
//! - `settle.rs`, `restart.rs` and `sweep.rs` do what nobody waits for.

mod access;
mod budgets;
mod course;
mod damage;
mod ledger;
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

use tokio::sync::oneshot;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{BodyPoint, StorageState, UserId};
use zettel_collab::{CloseReason, EditRefused, Plan, Policy, Settings, StoredBody};
use zettel_db::Db;
use zettel_db::body::BodyRef;
use zettel_doc::engine::MessageLimits;
use zettel_doc::schema::engine_config;

use crate::{AppState, Cpu};
use budgets::Budgets;
use course::{Helm, Phase};
use registry::Registry;
use room::ToRoom;
use saver::Saver;
use settle::Settler;
use watch::Watchers;

/// How long rooms have to save what they took when the server stops.
const LAST_SAVES: Duration = Duration::from_secs(6);
/// And to say goodbye after that, without having saved it.
const LAST_WORDS: Duration = Duration::from_millis(500);

/// How long a room stays open that nobody is in, when there are many.
const EMPTY_WHEN_CROWDED: Duration = Duration::from_secs(2);

/// The open pages of this server. Clones share them.
#[derive(Debug, Clone)]
pub struct Collab {
    /// `None` for a server that may not write bodies. Nobody can open a page there, and everything else
    /// works.
    rooms: Option<Arc<Rooms>>,
    cpu: Cpu,
}

/// What rooms, sockets and the work in the background share.
#[derive(Debug)]
struct Rooms {
    store: Arc<dyn BodyStore>,
    cpu: Cpu,
    settings: Settings,
    helm: Arc<Helm>,
    registry: Registry,
    saver: Arc<Saver>,
    settler: Settler,
    budgets: Budgets,
    watchers: Watchers,
    /// One task for each room.
    tasks: TaskTracker,
    background: TaskTracker,
    /// Ends the work in the background.
    stop: CancellationToken,
}

impl Collab {
    /// Rooms that save in `store`, and compute on `cpu`. Call it inside a runtime: saving, and what a server
    /// before this one has left undone, begins at once.
    #[must_use]
    pub fn new(store: impl BodyStore, cpu: Cpu) -> Self {
        Self::with_policy(store, cpu, Policy::default())
    }

    /// The same with other numbers, for a test that does not wait as long.
    #[must_use]
    pub fn with_policy(store: impl BodyStore, cpu: Cpu, policy: Policy) -> Self {
        let rooms = Arc::new(Rooms {
            store: Arc::new(store),
            cpu: cpu.clone(),
            settings: Settings {
                policy,
                document: engine_config(),
                messages: MessageLimits::default(),
            },
            helm: Arc::default(),
            registry: Registry::default(),
            saver: Arc::default(),
            settler: Settler::default(),
            budgets: Budgets::default(),
            watchers: Watchers::default(),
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
            let watching = watch::run(Arc::clone(rooms), db.signals(), rooms.stop.clone());
            rooms.background.spawn(watching);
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
        let (reply, answer) = oneshot::channel();
        let edit = ToRoom::Edit {
            plan,
            author,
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
    /// Whether empty rooms have to go sooner, so that others find a place.
    fn is_crowded(&self) -> bool {
        self.registry.is_crowded() || self.budgets.is_crowded()
    }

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

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(socket::open_page_socket))
}
