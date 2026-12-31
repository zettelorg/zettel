//! An open room: what it waits for, and one thing after another.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use axum::body::Bytes;
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::{JoinError, JoinSet};
use zettel_api::{AccessLevel, BodyPoint, StorageState, UserId};
use zettel_collab::{
    Allowance, BatchOutcome, CloseReason, EditRefused, EditTicket, Generation, Input, Output,
    PeerId, Plan, Room,
};
use zettel_doc::engine::{ClientId, EditRefusal, OctoEngine, UpdateWeight};

use super::accounts::Accounts;
use super::alone::{Alone, next};
use super::footprint::Footprint;
use super::jobs::Done;
use super::opening::OpenRoom;
use super::{End, Enter, ToRoom};
use crate::Lane;
use crate::collab::course::{Course, Phase};
use crate::collab::memory::{Load, ROOM};
use crate::collab::outbox::Outbox;
use crate::collab::registry::{Handle, Stage};
use crate::collab::saver::{Page, SavedRoom};
use crate::collab::unread::Unread;
use crate::collab::{Rooms, now, sleep_until};

/// The ends of saves that may wait. There is one batch out at a time, and one more if one was given up.
const OUTCOMES: usize = 4;

#[derive(Debug)]
pub(super) struct Peer {
    pub(super) account: UserId,
    /// What the room knows that they may do. `None` before they enter.
    level: Option<AccessLevel>,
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
    /// Others need the memory, or somebody has come or left.
    News,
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
    /// What is on its way: edits that are not saved, and frames that somebody has not read.
    moving: Load,
    footprint: Footprint,
    /// The last document that went to somebody.
    pub(super) unread: Unread,
    /// What the room has to hear next, because of what it said.
    pub(super) next: VecDeque<Input>,
    storage: StorageState,
    /// Somebody who has the room for themselves.
    alone: Option<Alone>,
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
        Self {
            saved: rooms.saver.add(handle.id, page),
            moving: rooms.budgets.room_load(workspace),
            footprint: opened.footprint,
            unread: Unread::default(),
            accounts: Accounts::new(page_id, slot),
            generation: opened.body.generation,
            room: Some(opened.room),
            peers: BTreeMap::new(),
            not_read: BTreeSet::new(),
            tickets: 0,
            answers: HashMap::new(),
            outcomes: ended,
            jobs: JoinSet::new(),
            next: VecDeque::new(),
            storage: StorageState::Ok,
            alone: None,
            rooms,
            handle,
        }
    }

    /// What takes most of its memory, and what counts that. Everything else goes.
    pub(super) fn into_memory(self) -> (Option<Box<Room<OctoEngine>>>, Footprint) {
        (self.room, self.footprint)
    }

    /// Goes on until the room ends.
    pub(super) async fn run(&mut self, mut letters: mpsc::Receiver<ToRoom>) -> End {
        let mut course = self.rooms.helm.follow();
        course.mark_changed();
        let mut changes = self.rooms.budgets.changes();
        self.handle.say(Stage::Open(self.generation));
        loop {
            self.weigh();
            if let Some(account) = self.handle.closed_for() {
                self.send_everybody_away(account);
                if let Err(end) = self.input(Input::Deadline).await {
                    return end;
                }
            }
            if self.makes_way() {
                return End::Evicted;
            }
            let event = self.wait(&mut letters, &mut course, &mut changes).await;
            if let Err(end) = self.happen(event).await {
                return end;
            }
        }
    }

    /// The page is closed because others need its memory and `account` has far more than they have. The browsers have
    /// what is not saved, and come back. Whoever is only there as well is not told to close anything.
    fn send_everybody_away(&mut self, account: UserId) {
        let peers = self.peers.iter().map(|(id, peer)| (*id, peer.account));
        for (id, theirs) in peers.collect::<Vec<_>>() {
            let why = if theirs == account {
                CloseReason::TooMuchOpen
            } else {
                CloseReason::Busy
            };
            self.hang_up(id, why);
            self.next.push_back(Input::Leave(id));
        }
    }

    /// Whether the room goes now because others need its memory. Nobody is in it, and everything is saved.
    fn makes_way(&self) -> bool {
        let may_go = |room: &Room<OctoEngine>| self.handle.is_leaving() && room.may_go();
        let Some(room) = self.room.as_ref().filter(|room| may_go(room)) else {
            return false;
        };
        // A page that is closed waits for nobody: a socket ends when its client has read what comes before that.
        let goes = self.handle.closed_for().is_some() || self.rooms.registry.close(&self.handle);
        if goes && !room.is_settled() {
            // Somebody has to do that instead.
            self.rooms.left_behind.notify_one();
        }
        goes
    }

    async fn wait(
        &mut self,
        letters: &mut mpsc::Receiver<ToRoom>,
        course: &mut watch::Receiver<Course>,
        changes: &mut watch::Receiver<u64>,
    ) -> Event {
        let room = self.room.as_ref();
        let deadline = room.and_then(|room| room.next_deadline());
        let alone = self.alone.as_mut().and_then(Alone::ends);
        let at = [deadline, self.accounts.next_change(), alone];
        let at = at.into_iter().flatten().min();
        // While it reads its document again, everything stays where it is, and slows down whoever sends.
        let is_listening = room.is_some_and(|room| !room.is_waiting());
        tokio::select! {
            biased;
            // The server has the other end of these for as long as a room is open.
            Ok(()) = course.changed() => Event::Course(*course.borrow_and_update()),
            Some(outcome) = self.outcomes.recv() => Event::Saved(outcome),
            Some(done) = self.jobs.join_next() => Event::Job(done),
            () = self.handle.news() => Event::News,
            () = sleep_until(at) => Event::Time,
            Ok(()) = changes.changed() => Event::Time,
            letter = next(letters, &mut self.alone), if is_listening => letter.map_or(Event::Nobody, Event::Letter),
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
            Event::News => {
                // Whether it has to go is looked at after every event.
                self.footprint.look_who_is_there();
                Ok(())
            }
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
            Ok(Done::Reloaded(body, weight)) => {
                self.footprint.weighed(weight);
                self.handle.resize(&body.content);
                Input::Reloaded {
                    body: *body,
                    client: ClientId::random(),
                }
            }
            Ok(Done::Settled(wish, news)) => Input::Settled(wish, news),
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
                self.peers.insert(
                    reserve.peer,
                    Peer {
                        account,
                        level: None,
                        outbox: *outbox,
                    },
                );
                self.accounts.come(account, &self.rooms.budgets);
                self.look_at_allowances();
                self.input(Input::Reserve(reserve)).await
            }
            ToRoom::Enter(enter) => {
                let Enter {
                    entering,
                    room,
                    turn,
                } = *enter;
                if let Some(peer) = self.peers.get_mut(&entering.peer) {
                    // While somebody joins, the room only takes rights away: what was given is said again.
                    peer.level = None;
                    if let Some(room) = room {
                        peer.outbox.make_room(room);
                    }
                }
                self.input(Input::Enter(entering)).await?;
                drop(turn);
                Ok(())
            }
            ToRoom::Frame { peer, level, taken } => {
                self.tell_level(peer, level).await?;
                self.frame(peer, taken.frame, taken.weight).await?;
                // Only now is it counted in what the room has.
                self.weigh();
                drop(taken.loads);
                Ok(())
            }
            ToRoom::Level { peer, level } => self.tell_level(peer, level).await,
            ToRoom::Leave(peer) => {
                self.forget(peer);
                self.input(Input::Leave(peer)).await
            }
            ToRoom::Edit {
                plan,
                author,
                loads,
                reply,
            } => {
                self.edit(plan, author, reply).await?;
                self.weigh();
                drop(loads);
                Ok(())
            }
            ToRoom::Alone(alone) => {
                self.alone = Some(alone.begins());
                Ok(())
            }
            ToRoom::Words { range, reply } => {
                let is_large = self.room.as_ref().is_some_and(|room| room.is_large());
                self.ask(is_large, move |room| room.words_between(&range), reply)
                    .await
            }
            ToRoom::Quoted {
                quote,
                names,
                reply,
            } => {
                // It reads all of the text, whatever its size.
                self.ask(
                    true,
                    move |room| room.range_of(quote.as_str(), &names),
                    reply,
                )
                .await
            }
            ToRoom::HowFar {
                point,
                weight,
                reply,
            } => {
                let room = self.room.as_ref();
                let there = room.and_then(|room| room.state_vector_at(point));
                if there.is_some() {
                    self.grow(None);
                    self.footprint.weighed(weight);
                }
                // Whoever asked may have stopped waiting.
                let _ = reply.send(there);
                Ok(())
            }
        }
    }

    /// Answers a question about the document, and does what else follows from asking.
    async fn ask<T: Send + 'static>(
        &mut self,
        is_costly: bool,
        question: impl FnOnce(&mut Room<OctoEngine>) -> (T, Vec<Output>) + Send + 'static,
        reply: oneshot::Sender<T>,
    ) -> Result<(), End> {
        let (answer, outputs) = self.with_room(is_costly, question).await?;
        // Whoever asked may have stopped waiting.
        let _ = reply.send(answer);
        outputs.into_iter().try_for_each(|it| self.carry_out(it))
    }

    /// A change by the server.
    async fn edit(&mut self, plan: Plan, author: UserId, reply: Answer) -> Result<(), End> {
        let max = self.rooms.pools.most_of_page();
        if self.footprint.document() + plan.bytes() > max {
            let why = EditRefusal::DocumentTooLarge { max };
            // Whoever asked may have stopped waiting.
            let _ = reply.send(Err(EditRefused::Refused(why)));
            return Ok(());
        }
        let ticket = EditTicket(self.tickets);
        self.tickets += 1;
        self.answers.insert(ticket, reply);
        let edit = Input::Edit {
            plan,
            author,
            ticket,
        };
        self.input(edit).await?;
        self.grow(Some(author));
        Ok(())
    }

    /// Whoever takes a right away is told that it is done as soon as sockets wait for a look. After that nothing goes
    /// through that this person may not do any more, so each frame says by itself what they may.
    async fn tell_level(&mut self, peer: PeerId, level: AccessLevel) -> Result<(), End> {
        let known = self.peers.get_mut(&peer).map(|peer| &mut peer.level);
        if known.is_some_and(|known| known.replace(level) == Some(level)) {
            return Ok(());
        }
        self.input(Input::Level { peer, level }).await
    }

    async fn frame(
        &mut self,
        peer: PeerId,
        frame: Bytes,
        weight: Option<UpdateWeight>,
    ) -> Result<(), End> {
        if !self.count(peer, frame.len()) {
            return self.close(peer, CloseReason::Busy).await;
        }
        let account = self.peers.get(&peer).map(|peer| peer.account);
        let is_full = account.filter(|_| weight.is_some_and(|weight| self.is_full_with(weight)));
        if let Some(account) = is_full {
            let allowance = Allowance::Full;
            self.input(Input::Allow { account, allowance }).await?;
        }
        if weight.is_some() {
            self.handle.grow(frame.len());
        }
        self.input(Input::Frame { peer, frame }).await?;
        if let Some(account) = is_full {
            let allowance = self.accounts.allowance(account);
            self.input(Input::Allow { account, allowance }).await?;
        }
        self.grow(account);
        Ok(())
    }

    /// Whether an update makes the page larger than one may be. What only deletes is always taken.
    fn is_full_with(&self, update: UpdateWeight) -> bool {
        let most = self.rooms.pools.most_of_page();
        update.adds && self.footprint.document() + update.bytes > most
    }

    /// Counts a frame, of whatever kind, against the budget of its account. `false`: there is nothing left of it.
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

    async fn decide(&mut self, input: Input) -> Result<Vec<Output>, End> {
        let now = now();
        let is_costly = self
            .room
            .as_ref()
            .is_some_and(|room| room.is_costly(&input));
        let outputs = self.with_room(is_costly, move |room| room.handle(input, now));
        outputs.await
    }

    /// Something that takes long, such as a change on a page of several megabytes, goes to another thread
    /// with the whole room.
    async fn with_room<T: Send + 'static>(
        &mut self,
        is_costly: bool,
        work: impl FnOnce(&mut Room<OctoEngine>) -> T + Send + 'static,
    ) -> Result<T, End> {
        let Some(mut room) = self.room.take() else {
            return Err(End::Broken);
        };
        if !is_costly {
            let done = work(&mut room);
            self.room = Some(room);
            return Ok(done);
        }
        let work = self.rooms.cpu.run(Lane::Interactive, move || {
            let done = work(&mut room);
            (room, done)
        });
        match work.await {
            Ok((room, done)) => {
                self.room = Some(room);
                Ok(done)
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
        self.grow(None);
        let Some(room) = &self.room else { return };
        let unsaved = room.slot().unsaved().bytes;
        self.footprint
            .set_rest(ROOM + room.held().saturating_sub(unsaved));
        // Everybody on the page waits for the same frames, so whoever is furthest behind has all of them.
        let unread = self.peers.values().map(|peer| peer.outbox.shared()).max();
        self.moving.set(unsaved + unread.unwrap_or(0));
    }

    /// Counts what the document has grown by since the last time. If nobody has written it, the server has.
    fn grow(&mut self, author: Option<UserId>) {
        if let Some(room) = &self.room {
            self.footprint.grow(room.grown(), author);
        }
    }

    pub(super) fn time(&self) -> Instant {
        now()
    }
}
