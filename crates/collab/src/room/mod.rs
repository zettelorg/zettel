//! The room: one open page, and every decision about it.

mod claims;
mod deferred;
mod edits;
mod held;
mod io;
mod join;
mod log;
mod notes;
mod peers;
mod presence;
mod put_backs;
mod receipts;
mod reload;
mod saved;
mod settling;
mod start_over;
mod timers;
mod unchanged;
mod unseen;
mod updates;
mod work;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint, PageServerMessage, StorageState, UserId};
use zettel_doc::engine::{ClientId, DocEngine, LoadError};

pub use edits::QuoteRefused;
pub use io::{
    Allowance, EditRefused, Entering, Have, Input, OpenBody, Output, Plan, ReloadReason, Reserve,
    Settings, StartOverReason, StartOverResult,
};
pub use settling::{SettleNews, SettleWish, SettledSoFar, SnapshotNews};
pub use start_over::{FreshDocumentError, fresh_document};

use crate::batch::{EditTicket, PeerId};
use crate::close::CloseReason;
use crate::document::Document;
use crate::frames::{ClientFrame, ServerFrame, is_cursor};
use crate::policy::Policy;
use crate::slot::SaveSlot;
use crate::update::StateVector;
use claims::Claims;
use deferred::Deferred;
use log::Log;
use notes::Notes;
use peers::{Peer, Peers};
use presence::Presence;
use put_backs::PutBacks;
use settling::Settling;
use start_over::StartingOver;
use unchanged::Unchanged;
pub(crate) use work::ForLooks;
use work::Work;

/// An input over this size, or a document over that one, can keep a thread busy for more than a
/// millisecond.
const LARGE_FRAME: usize = 64 << 10;
const LARGE_DOCUMENT: usize = 1 << 20;
/// And one of this size is large for somebody who deletes all of it.
const MUCH_TO_DELETE: usize = 16 << 10;

/// The document, or why it is not at hand.
#[derive(Debug)]
enum Body<E> {
    Open(Document<E>),
    /// The document is broken or not what is stored, and is being read again.
    Reloading(reload::Trust),
    Over(CloseReason),
}

/// One open page.
///
/// It does no I/O and has no clock: it is told what happens and when, and answers with what to do.
/// Outputs have to be carried out in their order. While it waits for its document it keeps inputs for
/// later, so nothing is lost if they come, but it is better not to send it any:
/// [`Room::is_waiting`].
#[derive(Debug)]
pub struct Room<E> {
    settings: Settings,
    now: Instant,
    body: Body<E>,
    /// What came while the document was away.
    deferred: Deferred,
    log: Log,
    peers: Peers,
    claims: Claims,
    allowances: BTreeMap<UserId, Allowance>,
    /// What accounts have made the server do lately.
    work: Work,
    presence: Presence,
    notes: Notes,
    put_backs: PutBacks,
    /// Edits of the server that changed nothing, and the entry they wait for.
    unchanged_edits: Unchanged,
    settling: Settling,
    starting_over: StartingOver,
    storage: timers::Storage,
    last_edit: Option<Instant>,
    empty_since: Instant,
    has_said_ready: bool,
    /// The accounts whose sockets are not read at the moment.
    not_read: BTreeSet<UserId>,
    /// An entry of the batch that is out did not fit the document that was loaded.
    awaits_batch: bool,
    /// When to look whether a batch got lost.
    save_check_at: Option<Instant>,
    document_bytes: usize,
    grown: usize,
    out: Vec<Output>,
}

impl<E: DocEngine> Room<E> {
    /// Opens a page. `client` is a new id for the server's own edits. It loads the document, which can
    /// take a while for a large one.
    ///
    /// # Errors
    ///
    /// When the stored page cannot be read: it is damaged.
    pub fn open(
        body: OpenBody,
        client: ClientId,
        settings: Settings,
        now: Instant,
    ) -> Result<Self, LoadError> {
        let document = Document::load(&body.content, client, settings.document.clone())?;
        let log = Log::new(&body, &settings.policy);
        let notes = log.slot().reload_notes(&body.notes);
        let notes = Notes::loaded(notes, now + settings.policy.rescue);
        Ok(Self {
            now,
            deferred: Deferred::default(),
            log,
            peers: Peers::default(),
            claims: Claims::default(),
            allowances: BTreeMap::new(),
            work: Work::default(),
            presence: Presence::default(),
            notes,
            put_backs: PutBacks::default(),
            unchanged_edits: Unchanged::default(),
            settling: settling(&body, now, &settings.policy),
            starting_over: StartingOver::default(),
            storage: timers::Storage::default(),
            last_edit: None,
            empty_since: now,
            has_said_ready: false,
            not_read: BTreeSet::new(),
            awaits_batch: false,
            save_check_at: None,
            document_bytes: body.content.bytes(),
            grown: 0,
            body: Body::Open(document),
            settings,
            out: Vec::new(),
        })
    }

    /// What waits to be saved. The saver takes it from here.
    #[must_use]
    pub fn slot(&self) -> Arc<SaveSlot> {
        Arc::clone(self.log.slot())
    }

    /// The last entry that is stored.
    #[must_use]
    pub fn stored(&self) -> BodyPoint {
        self.log.stored_point()
    }

    /// The memory that everything which was written since the room was opened takes in the document. It never goes
    /// down: what was before is taken away from it. How large the document really is turns out when it is settled.
    #[must_use]
    pub fn grown(&self) -> usize {
        self.grown
    }

    /// Whether it waits for [`Input::Reloaded`].
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        matches!(self.body, Body::Reloading(_))
    }

    /// Whether reading through the page can take more than a millisecond, as [`Self::words_between`] does.
    #[must_use]
    pub fn is_large(&self) -> bool {
        self.document_bytes > LARGE_DOCUMENT
    }

    /// Whether handling this can take more than a millisecond. The server then moves the whole room
    /// to another thread for it.
    #[must_use]
    pub fn is_costly(&self, input: &Input) -> bool {
        let is_large = self.is_large();
        // The page is read to put a text back, or to find it.
        let has_notes = !self.notes.is_empty();
        match input {
            // Where somebody is on the page has nothing to do with what is on it.
            Input::Frame { frame, .. } if is_cursor(frame) => false,
            Input::Frame { peer, frame } => {
                // Its page has said that this puts a text back: that is looked for in all that it adds.
                let live = self.peers.get(*peer).and_then(Peer::live);
                let is_claimed = live.is_some_and(|live| live.rescue.is_some());
                let is_much = frame.len() > LARGE_FRAME || self.can_delete_much(frame);
                is_large || has_notes || is_claimed || is_much
            }
            Input::Reloaded { .. } => true,
            Input::Reserve(_) | Input::Enter(_) | Input::Edit { .. } => is_large,
            Input::Level { .. } | Input::Leave(_) | Input::Deadline | Input::Stop => has_notes,
            Input::Allow { .. }
            | Input::Saved(_)
            | Input::Settled(..)
            | Input::StartedOver(_)
            | Input::Storage(_)
            | Input::End(_) => false,
        }
    }

    /// Six bytes can delete a table with thousands of cells, and each is looked into. What an update
    /// deletes is written at its end, as a list. The number of nothing is a zero. No other list ends with
    /// one, unless a number is written longer than it has to be: then the byte before it says that it
    /// goes on.
    fn can_delete_much(&self, frame: &Bytes) -> bool {
        let is_nothing = matches!(frame[..], [.., before, 0] if before < 0x80);
        self.document_bytes > MUCH_TO_DELETE && !is_nothing
    }

    /// How far the document is, if it is exactly at this entry. A settle job that loaded the same
    /// entries compares it with its own before it stores a snapshot.
    #[must_use]
    pub fn state_vector_at(&self, point: BodyPoint) -> Option<StateVector> {
        let is_there = self.log.is_all_stored() && self.log.stored_point() == point;
        match &self.body {
            Body::Open(document) if is_there => document.state_vector().ok(),
            Body::Open(_) | Body::Reloading(_) | Body::Over(_) => None,
        }
    }

    /// Every decision of the room. It never blocks and never fails: what goes wrong is an output.
    pub fn handle(&mut self, input: Input, now: Instant) -> Vec<Output> {
        // A clock that goes back would make deadlines repeat.
        self.now = self.now.max(now);
        let is_awaited = self.awaits_batch && matches!(input, Input::Saved(_));
        if self.is_waiting() && !is_awaited && !input.needs_no_document() {
            self.defer(input);
        } else {
            self.dispatch(input);
        }
        while let Some(input) = self.next_deferred() {
            self.dispatch(input);
        }
        self.tick();
        std::mem::take(&mut self.out)
    }

    fn dispatch(&mut self, input: Input) {
        if let Body::Over(why) = self.body {
            return self.turn_away(input, why);
        }
        match input {
            Input::Reserve(reserve) => self.reserve(reserve),
            Input::Enter(entering) => self.enter(entering),
            Input::Frame { peer, frame } => self.frame(peer, &frame),
            Input::Level { peer, level } => self.level(peer, level),
            Input::Leave(peer) => self.forget(peer),
            Input::Allow { account, allowance } => self.allow(account, allowance),
            Input::Saved(outcome) => self.saved(&outcome),
            Input::Edit {
                plan,
                author,
                ticket,
            } => self.edit(plan, author, ticket),
            Input::Reloaded { body, client } => self.reloaded(&body, client),
            Input::Settled(wish, news) => self.settled(wish, news),
            Input::StartedOver(result) => self.started_over(result),
            Input::Storage(state) => self.storage.server = state,
            Input::Deadline => {}
            Input::Stop => self.stop(),
            Input::End(why) => self.end(why),
        }
    }

    /// The room is over, and whoever comes has to ask for a new one.
    fn turn_away(&mut self, input: Input, why: CloseReason) {
        match input {
            Input::Reserve(Reserve { peer, .. }) => self.out.push(Output::Close {
                peer,
                why: CloseReason::Restarting,
            }),
            Input::Edit { ticket, .. } => self.answer(ticket, Err(EditRefused::Ended(why))),
            Input::Enter(_)
            | Input::Frame { .. }
            | Input::Level { .. }
            | Input::Leave(_)
            | Input::Allow { .. }
            | Input::Saved(_)
            | Input::Reloaded { .. }
            | Input::Settled(..)
            | Input::StartedOver(_)
            | Input::Storage(_)
            | Input::Deadline
            | Input::Stop
            | Input::End(_) => {}
        }
    }

    fn document(&mut self) -> Option<&mut Document<E>> {
        match &mut self.body {
            Body::Open(document) => Some(document),
            Body::Reloading(_) | Body::Over(_) => None,
        }
    }

    fn frame(&mut self, id: PeerId, frame: &Bytes) {
        let Some(peer) = self.peers.get(id) else {
            // It was closed, and this was on its way.
            return;
        };
        if peer.live().is_none() {
            // Nobody sends anything before `ready`.
            return self.close(id, CloseReason::Invalid);
        }
        match ClientFrame::decode(frame, &self.settings.messages) {
            Ok(ClientFrame::Update(update)) => self.update(id, update),
            Ok(ClientFrame::Rescue(rescue)) => self.rescue(id, rescue),
            Ok(ClientFrame::Awareness(update)) => self.cursor(id, &update),
            Ok(ClientFrame::Join(_)) => self.close(id, CloseReason::Invalid),
            Err(error) => self.bad_frame(id, &error),
        }
    }

    fn allow(&mut self, account: UserId, allowance: Allowance) {
        match allowance {
            Allowance::Everything => self.allowances.remove(&account),
            Allowance::KnownClients | Allowance::Full | Allowance::Reading => {
                self.allowances.insert(account, allowance)
            }
        };
        // A socket takes nothing any more once an update was refused. If it could go on now, it has to
        // join again, and its browser would not know.
        let peers = self
            .peers
            .all_live()
            .map(|(id, _, live)| (id, live.receipts.has_refused()));
        let deaf = peers.filter(|(_, has_refused)| *has_refused);
        let deaf: Vec<_> = deaf.map(|(id, _)| id).collect();
        for id in deaf {
            let is_theirs = self.peers.get(id).map(Peer::account) == Some(account);
            if is_theirs && self.objection(id).is_none() {
                self.close(id, CloseReason::Restarting);
            }
        }
    }

    fn settled(&mut self, wish: SettleWish, news: SettleNews) {
        let policy = &self.settings.policy;
        self.settling.ended(wish, news, self.now, policy);
        match news {
            SettleNews::Diverged => self.reload(ReloadReason::Diverged),
            SettleNews::Done(_) | SettleNews::Failed => {}
        }
    }

    /// Sends one frame. The same bytes go to everybody in `to`.
    fn send(&mut self, to: Vec<PeerId>, frame: &ServerFrame) {
        if to.is_empty() {
            return;
        }
        for id in &to {
            if let Some(live) = self.peers.live_mut(*id) {
                live.last_sent = self.now;
            }
        }
        let frame = frame.encode();
        self.out.push(Output::Send { to, frame });
    }

    fn tell(&mut self, id: PeerId, message: PageServerMessage) {
        self.send(vec![id], &ServerFrame::Message(message));
    }

    fn answer(&mut self, ticket: EditTicket, result: Result<BodyPoint, EditRefused>) {
        self.out.push(Output::Answer { ticket, result });
    }

    fn close(&mut self, id: PeerId, why: CloseReason) {
        if self.peers.get(id).is_some() {
            self.out.push(Output::Close { peer: id, why });
            self.forget(id);
        }
    }

    fn close_all(&mut self, why: CloseReason) {
        for id in self.peers.ids() {
            self.close(id, why);
        }
    }

    /// Somebody has gone. What they sent is saved all the same.
    fn forget(&mut self, id: PeerId) {
        let Some(peer) = self.peers.remove(id) else {
            return;
        };
        self.claims.release(peer.client, id);
        if peer.live().is_some() {
            self.presence.leave(peer.client);
            self.notes.hand_over(peer.client, self.now);
        }
        self.empty_since = self.now;
    }

    /// The room is over. Whoever has edits that were not confirmed still has them.
    fn end(&mut self, why: CloseReason) {
        self.close_all(why);
        self.body = Body::Over(why);
        let unchanged = self.unchanged_edits.take_all();
        for ticket in self.log.slot().clear().into_iter().chain(unchanged) {
            self.answer(ticket, Err(EditRefused::Ended(why)));
        }
        while let Some(input) = self.deferred.pop() {
            self.turn_away(input, why);
        }
        self.out.push(Output::Over(why));
    }

    /// The level that a browser is told: while the page starts over, nobody goes on typing.
    fn shown_level(&self, level: AccessLevel) -> AccessLevel {
        if self.starting_over.is_open() {
            level
        } else {
            level.min(AccessLevel::View)
        }
    }

    fn level(&mut self, id: PeerId, level: AccessLevel) {
        let Some(peer) = self.peers.get_mut(id) else {
            return;
        };
        let client = peer.client;
        let before = match &mut peer.stage {
            peers::Stage::Reserved { level: told, .. } => {
                *told = Some(level);
                return;
            }
            peers::Stage::Waiting(waiting) => {
                waiting.level = level;
                return;
            }
            peers::Stage::Live(live) => std::mem::replace(&mut live.level, level),
        };
        if level < AccessLevel::Edit {
            self.notes.hand_over(client, self.now);
        }
        let shown = self.shown_level(level);
        let is_deaf = self
            .peers
            .live_mut(id)
            .is_some_and(|live| live.receipts.has_refused());
        if is_deaf && level >= AccessLevel::Edit && before < AccessLevel::Edit {
            // It takes no update any more since one was refused, so it has to join again.
            return self.close(id, CloseReason::Restarting);
        }
        if shown != self.shown_level(before) {
            self.tell(id, PageServerMessage::Level { level: shown });
        }
    }
}

fn settling(body: &OpenBody, now: Instant, policy: &Policy) -> Settling {
    let snapshot_bytes = body.content.snapshot.as_ref().map_or(0, Bytes::len);
    let log = body.content.log.iter().map(|entry| entry.as_bytes().len());
    Settling::new(
        body.last.seq,
        body.settled,
        snapshot_bytes,
        log,
        (now, policy),
    )
}

/// What people are told about storage when nothing is wrong.
const FINE: StorageState = StorageState::Ok;
