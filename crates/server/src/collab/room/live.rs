//! An open room: what it waits for, and one thing after another.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinError, JoinSet};
use zettel_api::{BodyPoint, StorageState, UserId};
use zettel_collab::{
    BatchOutcome, CloseReason, EditRefused, EditTicket, Generation, Input, Output, PeerId, Room,
};
use zettel_doc::engine::{ClientId, OctoEngine};

use super::accounts::Accounts;
use super::jobs::Done;
use super::opening::OpenRoom;
use super::{End, ToRoom};
use crate::Lane;
use crate::collab::course::{Course, Phase};
use crate::collab::ledger::Load;
use crate::collab::outbox::Outbox;
use crate::collab::registry::{Handle, Stage};
use crate::collab::saver::{Page, SavedRoom};
use crate::collab::{Rooms, now, sleep_until, stored_bytes};

/// The ends of saves that may wait. There is one batch out at a time, and one more if one was given up.
const OUTCOMES: usize = 4;

/// The first byte of a frame with an update. Cursors do not stay in the document.
const UPDATE: u8 = 0;

#[derive(Debug)]
pub(super) struct Peer {
    pub(super) account: UserId,
    pub(super) outbox: Outbox,
}

pub(super) type Answer = oneshot::Sender<Result<BodyPoint, EditRefused>>;

/// Something that a room waits for.
enum Event {
    Course(Course),
    Saved(BatchOutcome),
    Job(Result<Done, JoinError>),
    /// It is time for something, or an account may do more or less than before.
    Time,
    Letter(ToRoom),
    Nobody,
}

#[derive(Debug)]
pub(super) struct Live {
    pub(super) rooms: Arc<Rooms>,
    pub(super) handle: Arc<Handle>,
    pub(super) generation: Generation,
    /// `None` only while it is on another thread, and after that has panicked.
    room: Option<Box<Room<OctoEngine>>>,
    pub(super) peers: BTreeMap<PeerId, Peer>,
    /// The accounts that nothing more is read from at the moment.
    pub(super) not_read: BTreeSet<UserId>,
    pub(super) accounts: Accounts,
    tickets: u64,
    pub(super) answers: HashMap<EditTicket, Answer>,
    pub(super) saved: SavedRoom,
    outcomes: mpsc::Receiver<BatchOutcome>,
    pub(super) jobs: JoinSet<Done>,
    held: Load,
    document: Load,
    document_bytes: usize,
    /// What the room has to hear next, because of what it said.
    pub(super) next: VecDeque<Input>,
    storage: StorageState,
}

impl Live {
    pub(super) fn new(rooms: Arc<Rooms>, handle: Arc<Handle>, opened: OpenRoom) -> Self {
        let slot = opened.slot();
        let (outcomes, ended) = mpsc::channel(OUTCOMES);
        let page = Page {
            slot: Arc::clone(&slot),
            outcomes,
        };
        let (workspace, page_id) = (handle.body.workspace_id(), handle.body.page_id());
        let mut live = Self {
            saved: rooms.saver.add(handle.id, page),
            held: rooms.budgets.room_load(workspace),
            accounts: Accounts::new(page_id, slot),
            generation: opened.body.generation,
            room: Some(opened.room),
            peers: BTreeMap::new(),
            not_read: BTreeSet::new(),
            tickets: 0,
            answers: HashMap::new(),
            outcomes: ended,
            jobs: JoinSet::new(),
            document: opened.document,
            document_bytes: 0,
            next: VecDeque::new(),
            storage: StorageState::Ok,
            rooms,
            handle,
        };
        live.resize(opened.bytes);
        live
    }

    /// Goes on until the room ends.
    pub(super) async fn run(&mut self, mut letters: mpsc::Receiver<ToRoom>) -> End {
        let mut course = self.rooms.helm.follow();
        course.mark_changed();
        let mut changes = self.rooms.budgets.changes();
        self.handle.say(Stage::Open(self.generation));
        loop {
            let event = self.wait(&mut letters, &mut course, &mut changes).await;
            if let Err(end) = self.happen(event).await {
                return end;
            }
            self.weigh();
        }
    }

    async fn wait(
        &mut self,
        letters: &mut mpsc::Receiver<ToRoom>,
        course: &mut watch::Receiver<Course>,
        changes: &mut watch::Receiver<u64>,
    ) -> Event {
        let room = self.room.as_ref();
        let deadline = room.and_then(|room| room.next_deadline());
        let at = [deadline, self.accounts.next_change()];
        let at = at.into_iter().flatten().min();
        // While it reads its document again, everything stays where it is, and slows down whoever sends.
        let is_listening = room.is_some_and(|room| !room.is_waiting());
        tokio::select! {
            biased;
            // The server has the other end of these for as long as a room is open.
            Ok(()) = course.changed() => Event::Course(*course.borrow_and_update()),
            Some(outcome) = self.outcomes.recv() => Event::Saved(outcome),
            Some(done) = self.jobs.join_next() => Event::Job(done),
            () = sleep_until(at) => Event::Time,
            Ok(()) = changes.changed() => Event::Time,
            letter = letters.recv(), if is_listening => letter.map_or(Event::Nobody, Event::Letter),
        }
    }

    async fn happen(&mut self, event: Event) -> Result<(), End> {
        match event {
            Event::Course(course) => self.steer(course).await,
            Event::Saved(outcome) => self.input(Input::Saved(outcome)).await,
            Event::Job(done) => self.job_done(done).await,
            Event::Time => {
                self.look_at_allowances();
                self.input(Input::Deadline).await
            }
            Event::Letter(letter) => self.letter(letter).await,
            Event::Nobody => Err(End::Broken),
        }
    }

    async fn steer(&mut self, course: Course) -> Result<(), End> {
        if self.storage != course.storage {
            self.storage = course.storage;
            self.input(Input::Storage(course.storage)).await?;
        }
        match course.phase {
            Phase::Open => Ok(()),
            Phase::Stopping => self.input(Input::Stop).await,
            Phase::Over(why) => self.input(Input::End(why)).await,
        }
    }

    async fn job_done(&mut self, done: Result<Done, JoinError>) -> Result<(), End> {
        let input = match done {
            Ok(Done::Reloaded(body)) => {
                self.resize(stored_bytes(&body.content));
                Input::Reloaded {
                    body: *body,
                    client: ClientId::random(),
                }
            }
            Ok(Done::Settled(wish, news)) => {
                // Which the job has looked up. Until the next one, this counts what comes in.
                self.resize(self.handle.bytes());
                Input::Settled(wish, news)
            }
            Ok(Done::StartedOver(result)) => Input::StartedOver(result),
            Ok(Done::Ended(why)) => Input::End(why),
            Err(error) => {
                // Nobody knows which one it was, and the room would wait for its answer for ever.
                self.report(&error, "the background work of a page has a fault");
                return Err(End::Broken);
            }
        };
        self.input(input).await
    }

    async fn letter(&mut self, letter: ToRoom) -> Result<(), End> {
        match letter {
            ToRoom::Reserve { reserve, outbox } => {
                let account = reserve.person.user_id;
                outbox.read(!self.not_read.contains(&account));
                self.peers.insert(reserve.peer, Peer { account, outbox });
                self.accounts.come(account, &self.rooms.budgets);
                self.look_at_allowances();
                self.input(Input::Reserve(reserve)).await
            }
            ToRoom::Enter(entering) => self.input(Input::Enter(entering)).await,
            ToRoom::Frame { peer, frame, load } => {
                let bytes = frame.len();
                if self.count(peer, bytes) {
                    let is_update = frame.first() == Some(&UPDATE);
                    self.input(Input::Frame { peer, frame }).await?;
                    self.grow(if is_update { bytes } else { 0 });
                } else {
                    self.close(peer, CloseReason::Busy).await?;
                }
                // Only now is it counted in what the room holds.
                self.weigh();
                drop(load);
                Ok(())
            }
            ToRoom::Level { peer, level } => self.input(Input::Level { peer, level }).await,
            ToRoom::Leave(peer) => {
                self.forget(peer);
                self.input(Input::Leave(peer)).await
            }
            ToRoom::Edit {
                plan,
                author,
                reply,
            } => {
                let ticket = EditTicket(self.tickets);
                self.tickets += 1;
                self.answers.insert(ticket, reply);
                let edit = Input::Edit {
                    plan,
                    author,
                    ticket,
                };
                self.input(edit).await
            }
            ToRoom::HowFar { point, reply } => {
                let room = self.room.as_ref();
                // Whoever asked may have stopped waiting.
                let _ = reply.send(room.and_then(|room| room.state_vector_at(point)));
                Ok(())
            }
        }
    }

    /// Counts a frame against the budget of its account. `false`: there is nothing left of it.
    fn count(&mut self, peer: PeerId, bytes: usize) -> bool {
        let Some(peer) = self.peers.get(&peer) else {
            // The room does not know it any more either.
            return true;
        };
        let (budgets, now) = (&self.rooms.budgets, now());
        budgets.may_send(peer.account, now) && self.accounts.log(peer.account, bytes, budgets, now)
    }

    /// Closes a socket that the room would keep.
    async fn close(&mut self, peer: PeerId, why: CloseReason) -> Result<(), End> {
        self.hang_up(peer, why);
        self.input(Input::Leave(peer)).await
    }

    pub(super) fn hang_up(&mut self, peer: PeerId, why: CloseReason) {
        if let Some(gone) = self.forget(peer) {
            gone.outbox.close(why);
        }
    }

    pub(super) fn forget(&mut self, peer: PeerId) -> Option<Peer> {
        let gone = self.peers.remove(&peer)?;
        self.accounts.go(gone.account);
        Some(gone)
    }

    /// Tells the room what its accounts may do now.
    pub(super) fn look_at_allowances(&mut self) {
        let changed = self.accounts.changed(&self.rooms.budgets, now());
        let changed = changed
            .into_iter()
            .map(|(account, allowance)| Input::Allow { account, allowance });
        self.next.extend(changed);
    }

    /// Gives the room what is waiting, and then this, and does what it answers.
    async fn input(&mut self, input: Input) -> Result<(), End> {
        self.next.push_back(input);
        while let Some(input) = self.next.pop_front() {
            for output in self.decide(input).await? {
                self.carry_out(output)?;
            }
        }
        Ok(())
    }

    /// Something that takes long, such as a change on a page of several megabytes, goes to another thread
    /// with the whole room.
    async fn decide(&mut self, input: Input) -> Result<Vec<Output>, End> {
        let now = now();
        let Some(mut room) = self.room.take() else {
            return Err(End::Broken);
        };
        if !room.is_costly(&input) {
            let outputs = room.handle(input, now);
            self.room = Some(room);
            return Ok(outputs);
        }
        let work = self.rooms.cpu.run(Lane::Interactive, move || {
            let outputs = room.handle(input, now);
            (room, outputs)
        });
        match work.await {
            Ok((room, outputs)) => {
                self.room = Some(room);
                Ok(outputs)
            }
            Err(panic) => {
                self.report(&panic, "a room has a fault, and is opened again");
                Err(End::Broken)
            }
        }
    }

    fn report(&self, error: &(dyn std::error::Error + 'static), what: &str) {
        let page = self.handle.body.page_id().0;
        tracing::error!(error, ?page, "{what}");
    }

    /// Counts the memory that the room takes now.
    fn weigh(&mut self) {
        self.accounts.weigh();
        let room = self.room.as_ref().map_or(0, |room| room.held());
        // Everybody on the page waits for the same frames, so whoever is furthest behind has all of them.
        let unread = self.peers.values().map(|peer| peer.outbox.waiting()).max();
        self.held.set(room + unread.unwrap_or(0));
    }

    fn grow(&mut self, bytes: usize) {
        self.resize(self.document_bytes + bytes);
    }

    fn resize(&mut self, bytes: usize) {
        self.document_bytes = bytes;
        self.document.set(bytes);
        self.handle.resize(bytes);
    }

    pub(super) fn time(&self) -> Instant {
        now()
    }
}
