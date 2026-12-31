//! Which rooms are open, and who keeps them so.

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Instant;

use tokio::sync::{Notify, mpsc, oneshot, watch};
use zettel_api::{BodyPoint, UserId, WorkspaceId};
use zettel_collab::{CloseReason, Generation, PeerId, StateVector, StoredBody};
use zettel_db::body::BodyRef;

use super::budgets::SOCKETS_ON_PAGE;
use super::course::Phase;
use super::memory::{Amounts, Candidate, Occupied, Payer};
use super::room::{self, Letters, Shares, ToRoom};
use super::saver::RoomId;
use super::{Rooms, now, stored_bytes};

/// What may wait for a room. Beside it there is a place for everybody on the page to say that they leave.
const INBOX: usize = 256;

/// How far a room is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stage {
    Opening,
    Open(Generation),
    Over(CloseReason),
}

/// The accounts that have a seat in a room.
#[derive(Debug, Default)]
struct People {
    /// How many seats each of them has.
    seats: BTreeMap<UserId, usize>,
    /// Who was the last one to leave.
    last: Option<UserId>,
}

/// A room, for those who talk to it.
#[derive(Debug)]
pub(super) struct Handle {
    pub(super) id: RoomId,
    pub(super) body: BodyRef,
    inbox: mpsc::Sender<ToRoom>,
    /// For what waits for nobody: see [`Letters`].
    questions: mpsc::Sender<ToRoom>,
    stage: watch::Sender<Stage>,
    /// Of the document, as it is stored.
    bytes: AtomicUsize,
    /// Whether some of that is a log, which still has what was deleted.
    has_log: AtomicBool,
    people: Mutex<People>,
    /// The memory that the room takes, and because of whom.
    shares: Mutex<Shares>,
    /// Others need its memory, so it goes as soon as it can, unless somebody comes.
    is_leaving: AtomicBool,
    /// The same although somebody is there, because of what this account has. Nobody new is let in.
    closed_for: OnceLock<UserId>,
    /// Something of this has changed, or who is there.
    news: Notify,
}

impl Handle {
    pub(super) fn say(&self, stage: Stage) {
        self.stage.send_replace(stage);
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes.load(Ordering::Relaxed)
    }

    pub(super) fn resize(&self, content: &StoredBody) {
        self.bytes.store(stored_bytes(content), Ordering::Relaxed);
        let has_log = !content.log.is_empty();
        self.has_log.store(has_log, Ordering::Relaxed);
    }

    /// A snapshot of `after` bytes is stored instead of what were `before` bytes. More may have come meanwhile.
    pub(super) fn has_snapshot(&self, before: usize, after: usize) {
        let less = before.saturating_sub(after);
        // A room that loads its page again says anew how much it is, so it can be less by now.
        let smaller = |bytes: usize| Some(bytes.saturating_sub(less));
        let (Ok(bytes) | Err(bytes)) =
            self.bytes
                .try_update(Ordering::Relaxed, Ordering::Relaxed, smaller);
        self.has_log.store(bytes > before, Ordering::Relaxed);
    }

    /// Whether the document can be much smaller than [`bytes`](Self::bytes) says.
    pub(super) fn has_log(&self) -> bool {
        self.has_log.load(Ordering::Relaxed)
    }

    pub(super) fn grow(&self, bytes: usize) {
        self.bytes.fetch_add(bytes, Ordering::Relaxed);
        self.has_log.store(true, Ordering::Relaxed);
    }

    /// Nothing that holds the lock can leave the shares half changed, so a panic does not spoil them.
    pub(super) fn shares(&self) -> MutexGuard<'_, Shares> {
        self.shares.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(super) fn is_leaving(&self) -> bool {
        self.is_leaving.load(Ordering::Relaxed)
    }

    pub(super) fn closed_for(&self) -> Option<UserId> {
        self.closed_for.get().copied()
    }

    /// Everybody because of whom the room is there, each of them once: those who have a seat, or whoever left last.
    /// Nobody could be anything but the server itself, which has no limit, and somebody who leaves before the page is
    /// loaded would have that for nothing.
    pub(super) fn people(&self) -> Vec<UserId> {
        let people = self.seated();
        if people.seats.is_empty() {
            people.last.into_iter().collect()
        } else {
            people.seats.keys().copied().collect()
        }
    }

    /// The same as for the shares.
    fn seated(&self) -> MutexGuard<'_, People> {
        self.people.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn sit_down(&self, account: Option<UserId>) {
        if let Some(account) = account {
            *self.seated().seats.entry(account).or_default() += 1;
            self.news.notify_one();
        }
    }

    fn stand_up(&self, account: Option<UserId>) {
        let mut people = self.seated();
        if let Some(account) = account
            && let Some(seats) = people.seats.get_mut(&account)
        {
            *seats -= 1;
            if *seats == 0 {
                people.seats.remove(&account);
                people.last = Some(account);
            }
            drop(people);
            self.news.notify_one();
        }
    }

    /// What `payer` would get if this room went.
    fn amounts(&self, payer: Payer) -> Amounts {
        let shares = self.shares();
        let is_here = self.body.workspace_id() == payer.workspace;
        Amounts {
            account: payer.account.map_or(0, |account| shares.of(account)),
            workspace: if is_here { shares.all() } else { 0 },
            all: shares.all(),
        }
    }

    /// Ready when the room is to go, or somebody has come or left.
    pub(super) async fn news(&self) {
        self.news.notified().await;
    }

    /// How far the document of the room is, if it is exactly at this entry. Then `weight` is what it takes.
    pub(super) async fn how_far(&self, point: BodyPoint, weight: usize) -> Option<StateVector> {
        let (reply, answer) = oneshot::channel();
        let question = ToRoom::HowFar {
            point,
            weight,
            reply,
        };
        // Without a room, there is nothing to compare with.
        self.questions.send(question).await.ok()?;
        answer.await.ok()?
    }
}

#[derive(Debug)]
struct Entry {
    handle: Arc<Handle>,
    /// How many keep it open.
    seats: usize,
    /// Since when that is nobody.
    empty_since: Instant,
}

#[derive(Debug, Default)]
pub(super) struct Registry {
    rooms: Mutex<HashMap<BodyRef, Entry>>,
    /// Rooms that are over, and whose memory is not free yet. Whoever looks for more has to know that it is on its
    /// way, or another page would go for the same.
    going: Mutex<HashMap<RoomId, Arc<Handle>>>,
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

    fn going(&self) -> MutexGuard<'_, HashMap<RoomId, Arc<Handle>>> {
        self.going.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The memory of a room that is over is free now.
    pub(super) fn is_free(&self, handle: &Handle) {
        self.going().remove(&handle.id);
    }

    /// Whether an account has another page open than this one.
    fn has_another(&self, account: UserId, body: BodyRef) -> bool {
        let rooms = self.lock();
        let mut others = rooms.values().filter(|entry| entry.handle.body != body);
        others.any(|entry| entry.handle.seated().seats.contains_key(&account))
    }

    pub(super) fn has(&self, body: BodyRef) -> bool {
        self.lock().contains_key(&body)
    }

    /// The rooms that nobody is in, with those that are over, and what `payer` would get if they went.
    pub(super) fn empty(&self, payer: Payer) -> Vec<Candidate<Arc<Handle>>> {
        let rooms = self.lock();
        let going = self.going();
        let over = going.values().map(|handle| Candidate {
            who: Arc::clone(handle),
            since: now(),
            amounts: handle.amounts(payer),
            is_going: true,
        });
        let empty = rooms.values().filter(|entry| entry.seats == 0);
        let candidate = |entry: &Entry| Candidate {
            who: Arc::clone(&entry.handle),
            since: entry.empty_since,
            amounts: entry.handle.amounts(payer),
            is_going: entry.handle.is_leaving(),
        };
        empty.map(candidate).chain(over).collect()
    }

    /// The rooms that somebody is in.
    pub(super) fn occupied(&self, payer: Payer) -> Vec<Occupied<Arc<Handle>>> {
        let rooms = self.lock();
        let occupied = rooms.values().filter(|entry| entry.seats > 0);
        let page = |entry: &Entry| Occupied {
            who: Arc::clone(&entry.handle),
            amounts: entry.handle.amounts(payer),
            parts: entry.handle.shares().accounts().collect(),
            is_going: entry.handle.closed_for().is_some(),
        };
        occupied.map(page).collect()
    }

    /// Closes a page to everybody who has it open, because of what `account` has. It saves what it has before it goes.
    pub(super) fn close_page(&self, handle: &Handle, account: UserId) {
        // Whoever takes a seat holds this lock too.
        let _rooms = self.lock();
        handle.is_leaving.store(true, Ordering::Relaxed);
        handle.closed_for.get_or_init(|| account);
        handle.news.notify_one();
    }

    /// Has a room go that nobody is in. It saves what it has before that.
    pub(super) fn send_away(&self, handle: &Handle) {
        // Whoever takes a seat holds this lock too, and takes it back.
        let rooms = self.lock();
        if rooms
            .get(&handle.body)
            .is_some_and(|entry| entry.handle.id == handle.id && entry.seats == 0)
        {
            handle.is_leaving.store(true, Ordering::Relaxed);
            handle.news.notify_one();
        }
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
        if is_it && let Some(entry) = rooms.remove(&handle.body) {
            // While this lock is held, so that nobody finds it on neither of the two lists.
            self.going().insert(handle.id, entry.handle);
        }
        is_it
    }

    fn stand_up(&self, handle: &Handle) {
        let mut rooms = self.lock();
        if let Some(entry) = rooms.get_mut(&handle.body)
            && entry.handle.id == handle.id
        {
            entry.seats = entry.seats.saturating_sub(1);
            entry.empty_since = now();
        }
    }
}

impl Rooms {
    /// What to tell somebody who is refused a page, or loses it: that they have too much open only if there is
    /// something else that they could close.
    pub(super) fn as_told_to(
        &self,
        account: Option<UserId>,
        body: BodyRef,
        why: CloseReason,
    ) -> CloseReason {
        let could_close = || account.is_some_and(|who| self.registry.has_another(who, body));
        if why == CloseReason::TooMuchOpen && !could_close() {
            CloseReason::Busy
        } else {
            why
        }
    }

    /// A seat in the room of this page for `account`, or for the server itself. The room is opened if it is not open.
    ///
    /// This waits for nothing: see [`Seat::opened`].
    pub(super) fn seat(
        self: &Arc<Self>,
        body: BodyRef,
        account: Option<UserId>,
    ) -> Result<Seat, CloseReason> {
        let mut rooms = self.registry.lock();
        match self.helm.course().phase {
            Phase::Open => {}
            Phase::Stopping => return Err(CloseReason::Stopping),
            Phase::Over(why) => return Err(why),
        }
        if let Some(entry) = rooms.get_mut(&body) {
            if entry.handle.closed_for().is_some() {
                return Err(CloseReason::Busy);
            }
            entry.seats += 1;
            entry.handle.is_leaving.store(false, Ordering::Relaxed);
            return Ok(self.sit(&entry.handle, account));
        }
        let (inbox, everybody) = mpsc::channel(INBOX + SOCKETS_ON_PAGE);
        // One piece of work at a time asks something of its room.
        let (questions, asked) = mpsc::channel(1);
        let letters = Letters {
            questions: asked,
            everybody,
        };
        let handle = Arc::new(Handle {
            id: RoomId(self.registry.next_id()),
            body,
            inbox,
            questions,
            stage: watch::Sender::new(Stage::Opening),
            bytes: AtomicUsize::new(0),
            has_log: AtomicBool::new(false),
            people: Mutex::default(),
            shares: Mutex::default(),
            is_leaving: AtomicBool::new(false),
            closed_for: OnceLock::new(),
            news: Notify::new(),
        });
        let seat = self.sit(&handle, account);
        let entry = Entry {
            handle: Arc::clone(&handle),
            seats: 1,
            empty_since: now(),
        };
        rooms.insert(body, entry);
        drop(rooms);
        let run = room::run(Arc::clone(self), Arc::clone(&handle), letters);
        self.tasks.spawn(run);
        Ok(seat)
    }

    fn sit(self: &Arc<Self>, handle: &Arc<Handle>, account: Option<UserId>) -> Seat {
        handle.sit_down(account);
        Seat {
            account,
            rooms: Arc::clone(self),
            handle: Arc::clone(handle),
            leaving: None,
        }
    }
}

/// Keeps a room open. When it is dropped, the room hears that its peer has left, if it had one.
#[derive(Debug)]
pub(super) struct Seat {
    account: Option<UserId>,
    rooms: Arc<Rooms>,
    handle: Arc<Handle>,
    /// The place in the inbox is taken when somebody comes, so it is there when they go.
    leaving: Option<(PeerId, mpsc::OwnedPermit<ToRoom>)>,
}

impl Seat {
    pub(super) fn bytes(&self) -> usize {
        self.handle.bytes()
    }

    pub(super) fn has_log(&self) -> bool {
        self.handle.has_log()
    }

    pub(super) fn rooms(&self) -> &Rooms {
        &self.rooms
    }

    pub(super) fn workspace(&self) -> WorkspaceId {
        self.handle.body.workspace_id()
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

    /// The same, or `None` if the room goes on.
    pub(super) fn has_ended(&self) -> Option<CloseReason> {
        match *self.handle.stage.borrow() {
            Stage::Over(why) => Some(why),
            Stage::Opening | Stage::Open(_) => None,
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

    /// How many letters the room has not taken yet.
    #[cfg(test)]
    pub(super) fn waiting(&self) -> usize {
        self.handle.inbox.max_capacity() - self.handle.inbox.capacity()
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        if let Some((peer, place)) = self.leaving.take() {
            place.send(ToRoom::Leave(peer));
        }
        // After that, so that the room never thinks that it is empty and has somebody in it.
        self.handle.stand_up(self.account);
        self.rooms.registry.stand_up(&self.handle);
    }
}
