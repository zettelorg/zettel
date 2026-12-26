//! Which rooms are open, and who keeps them so.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{mpsc, oneshot, watch};
use zettel_api::{BodyPoint, UserId};
use zettel_collab::{CloseReason, Generation, PeerId, StateVector};
use zettel_db::body::BodyRef;

use super::Rooms;
use super::budgets::{Budgets, SOCKETS_ON_PAGE};
use super::course::Phase;
use super::room::{self, ToRoom};
use super::saver::RoomId;

/// What may wait for a room. Beside it there is a place for everybody on the page to say that they leave.
const INBOX: usize = 256;

/// From how many rooms on one that nobody is in goes sooner.
const MANY_ROOMS: usize = 1_000;

/// How far a room is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Opening,
    Open(Generation),
    Over(CloseReason),
}

/// A room, for those who talk to it.
#[derive(Debug)]
pub(super) struct Handle {
    pub(super) id: RoomId,
    pub(super) body: BodyRef,
    pub(super) opener: Option<UserId>,
    inbox: mpsc::Sender<ToRoom>,
    stage: watch::Sender<Stage>,
    /// Of the document, as it is stored.
    bytes: AtomicUsize,
}

impl Handle {
    pub(super) fn say(&self, stage: Stage) {
        self.stage.send_replace(stage);
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    pub(super) fn resize(&self, bytes: usize) {
        self.bytes.store(bytes, Ordering::Relaxed);
    }

    /// How far the document of the room is, if it is exactly at this entry.
    pub(super) async fn how_far(&self, point: BodyPoint) -> Option<StateVector> {
        let (reply, answer) = oneshot::channel();
        let asked = self.inbox.send(ToRoom::HowFar { point, reply }).await;
        // Without a room, there is nothing to compare with.
        asked.ok()?;
        answer.await.ok()?
    }
}

#[derive(Debug)]
struct Entry {
    handle: Arc<Handle>,
    /// How many keep it open.
    seats: usize,
}

#[derive(Debug, Default)]
pub(super) struct Registry {
    rooms: Mutex<HashMap<BodyRef, Entry>>,
    ids: AtomicU64,
}

impl Registry {
    /// For rooms and sockets: no number is given out twice.
    pub(super) fn next_id(&self) -> u64 {
        self.ids.fetch_add(1, Ordering::Relaxed)
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> MutexGuard<'_, HashMap<BodyRef, Entry>> {
        self.rooms.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn has(&self, body: BodyRef) -> bool {
        self.lock().contains_key(&body)
    }

    pub(super) fn is_crowded(&self) -> bool {
        self.lock().len() > MANY_ROOMS
    }

    /// Takes a room out that nobody has a seat in. Whoever comes next opens a new one. `false`: somebody
    /// has just come.
    pub(super) fn close(&self, handle: &Handle) -> bool {
        self.remove_if(handle, |entry| entry.seats == 0)
    }

    /// Takes a room out that is over.
    pub(super) fn forget(&self, handle: &Handle) {
        self.remove_if(handle, |_| true);
    }

    fn remove_if(&self, handle: &Handle, may_go: impl FnOnce(&Entry) -> bool) -> bool {
        let mut rooms = self.lock();
        let entry = rooms.get(&handle.body);
        let is_it = entry.is_some_and(|entry| entry.handle.id == handle.id && may_go(entry));
        if is_it {
            rooms.remove(&handle.body);
        }
        is_it
    }

    fn stand_up(&self, handle: &Handle) {
        let mut rooms = self.lock();
        if let Some(entry) = rooms.get_mut(&handle.body)
            && entry.handle.id == handle.id
        {
            entry.seats = entry.seats.saturating_sub(1);
        }
    }
}

impl Rooms {
    /// A seat in the room of this page, which is opened if it is not open. It counts for `opener` then.
    ///
    /// This waits for nothing: see [`Seat::opened`].
    pub(super) fn seat(
        self: &Arc<Self>,
        body: BodyRef,
        opener: Option<UserId>,
    ) -> Result<Seat, CloseReason> {
        let mut rooms = self.registry.lock();
        match self.helm.course().phase {
            Phase::Open => {}
            Phase::Stopping => return Err(CloseReason::Stopping),
            Phase::Over(why) => return Err(why),
        }
        if let Some(entry) = rooms.get_mut(&body) {
            entry.seats += 1;
            return Ok(self.sit(&entry.handle));
        }
        let place = self.budgets.room(body.workspace_id(), opener);
        let place = place.ok_or(CloseReason::Busy)?;
        let (inbox, letters) = mpsc::channel(INBOX + SOCKETS_ON_PAGE);
        let handle = Arc::new(Handle {
            id: RoomId(self.registry.next_id()),
            body,
            opener,
            inbox,
            stage: watch::Sender::new(Stage::Opening),
            bytes: AtomicUsize::new(0),
        });
        let entry = Entry {
            handle: Arc::clone(&handle),
            seats: 1,
        };
        rooms.insert(body, entry);
        drop(rooms);
        let run = room::run(Arc::clone(self), Arc::clone(&handle), letters);
        self.tasks.spawn(async move {
            run.await;
            drop(place);
        });
        Ok(self.sit(&handle))
    }

    fn sit(self: &Arc<Self>, handle: &Arc<Handle>) -> Seat {
        Seat {
            rooms: Arc::clone(self),
            handle: Arc::clone(handle),
            leaving: None,
        }
    }
}

/// Keeps a room open. When it is dropped, the room hears that its peer has left, if it had one.
#[derive(Debug)]
pub(super) struct Seat {
    rooms: Arc<Rooms>,
    handle: Arc<Handle>,
    /// The place in the inbox is taken when somebody comes, so it is there when they go.
    leaving: Option<(PeerId, mpsc::OwnedPermit<ToRoom>)>,
}

impl Seat {
    pub(super) fn bytes(&self) -> usize {
        self.handle.bytes()
    }

    pub(super) fn budgets(&self) -> &Budgets {
        &self.rooms.budgets
    }

    /// Waits until the page is loaded, and says which of its documents it is.
    pub(super) async fn opened(&self) -> Result<Generation, CloseReason> {
        let mut stage = self.handle.stage.subscribe();
        let is_known = stage.wait_for(|stage| *stage != Stage::Opening).await;
        // The handle has the other end.
        match is_known.map(|stage| *stage) {
            Ok(Stage::Open(generation)) => Ok(generation),
            Ok(Stage::Over(why)) => Err(why),
            Ok(Stage::Opening) | Err(_) => Err(CloseReason::Restarting),
        }
    }

    /// Why the room is gone.
    pub(super) fn end(&self) -> CloseReason {
        match *self.handle.stage.borrow() {
            Stage::Over(why) => why,
            Stage::Opening | Stage::Open(_) => CloseReason::Restarting,
        }
    }

    /// From now on, `peer` leaves the room with this seat.
    pub(super) async fn leave_as(&mut self, peer: PeerId) -> Result<(), CloseReason> {
        let place = self.handle.inbox.clone().reserve_owned().await;
        let place = place.map_err(|_gone| self.end())?;
        self.leaving = Some((peer, place));
        Ok(())
    }

    /// Waits while the inbox is full, which slows down whoever sends.
    pub(super) async fn send(&self, letter: ToRoom) -> Result<(), CloseReason> {
        let sent = self.handle.inbox.send(letter).await;
        sent.map_err(|_gone| self.end())
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some((peer, place)) = self.leaving.take() {
            place.send(ToRoom::Leave(peer));
        }
        // After that, so that the room never thinks that it is empty and has somebody in it.
        self.rooms.registry.stand_up(&self.handle);
    }
}
