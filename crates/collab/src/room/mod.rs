//! The room: one open page, and every decision about it.

mod claims;
mod edits;
mod io;
mod join;
mod log;
mod notes;
mod peers;
mod presence;
mod receipts;
mod reload;
mod saved;
mod settling;
mod start_over;
mod timers;
mod unseen;
mod updates;

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint, PageServerMessage, StorageState, UserId};
use zettel_doc::engine::{ClientId, DocEngine, LoadError};

pub use io::{
    Allowance, EditRefused, Entering, Have, Input, OpenBody, Output, Plan, ReloadReason, Reserve,
    Settings, StartOverReason, StartOverResult,
};
pub use settling::{SettleNews, SettleWish, SettledSoFar, SnapshotNews};
pub use start_over::{FreshDocumentError, fresh_document};

use crate::close::CloseReason;
use crate::document::Document;
use crate::frames::{ClientFrame, ServerFrame};
use crate::policy::Policy;
use crate::position::LogSeq;
use crate::slot::{EditTicket, PeerId, SaveSlot};
use crate::update::StateVector;
use claims::Claims;
use log::Log;
use notes::Notes;
use peers::Peers;
use presence::Presence;
use settling::Settling;
use start_over::StartingOver;
use unseen::Taken;

/// An input over this size, or a document over that one, can keep a thread busy for more than a
/// millisecond.
const LARGE_FRAME: usize = 64 << 10;
const LARGE_DOCUMENT: usize = 1 << 20;

/// The document, or why it is not at hand.
#[derive(Debug)]
enum Body<E> {
    Open(Document<E>),
    /// An update was applied that deleted text unseen, and the text is being looked up.
    Asking(Document<E>, Box<Taken>),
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
    deferred: VecDeque<Input>,
    log: Log,
    peers: Peers,
    claims: Claims,
    allowances: BTreeMap<UserId, Allowance>,
    presence: Presence,
    notes: Notes,
    /// Edits of the server that changed nothing, and the entry they wait for.
    unchanged_edits: Vec<(EditTicket, LogSeq)>,
    settling: Settling,
    starting_over: StartingOver,
    storage: timers::Storage,
    last_edit: Option<Instant>,
    empty_since: Instant,
    has_said_ready: bool,
    document_bytes: usize,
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
        let mut notes = Notes::default();
        for text in body.notes.iter().cloned() {
            notes.add(text, None, now + settings.policy.rescue);
        }
        Ok(Self {
            now,
            deferred: VecDeque::new(),
            log: Log::new(body.body, body.writer, body.last, &settings.policy),
            peers: Peers::default(),
            claims: Claims::default(),
            allowances: BTreeMap::new(),
            presence: Presence::default(),
            notes,
            unchanged_edits: Vec::new(),
            settling: settling(&body, now, &settings.policy),
            starting_over: StartingOver::default(),
            storage: timers::Storage::default(),
            last_edit: None,
            empty_since: now,
            has_said_ready: false,
            document_bytes: body.content.bytes(),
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

    /// Whether it waits for [`Input::Reloaded`] or [`Input::UnseenFound`].
    #[must_use]
    pub fn is_waiting(&self) -> bool {
        matches!(self.body, Body::Asking(..) | Body::Reloading(_))
    }

    /// Whether handling this can take more than a millisecond. The server then moves the whole room
    /// to another thread for it.
    #[must_use]
    pub fn is_costly(&self, input: &Input) -> bool {
        let is_large = self.document_bytes > LARGE_DOCUMENT;
        match input {
            Input::Frame { frame, .. } => frame.len() > LARGE_FRAME,
            Input::Reloaded { .. } => true,
            Input::Reserve(_) | Input::Enter(_) | Input::Edit { .. } | Input::UnseenFound(_) => {
                is_large
            }
            Input::Deadline => is_large && !self.notes.is_empty(),
            Input::Level { .. }
            | Input::Leave(_)
            | Input::Allow { .. }
            | Input::Saved(_)
            | Input::Settled(_)
            | Input::StartedOver(_)
            | Input::Storage(_)
            | Input::Stop
            | Input::End(_) => false,
        }
    }

    /// How far the document is, if it is exactly at this entry. A settle job that loaded the same
    /// entries compares it with its own before it stores a snapshot.
    #[must_use]
    pub fn state_vector_at(&self, point: BodyPoint) -> Option<StateVector> {
        let is_there = self.log.is_all_stored() && self.log.stored_point() == point;
        match &self.body {
            Body::Open(document) if is_there => document.state_vector().ok(),
            Body::Open(_) | Body::Asking(..) | Body::Reloading(_) | Body::Over(_) => None,
        }
    }

    /// Every decision of the room. It never blocks and never fails: what goes wrong is an output.
    pub fn handle(&mut self, input: Input, now: Instant) -> Vec<Output> {
        // A clock that goes back would make deadlines repeat.
        self.now = self.now.max(now);
        if self.is_waiting() && !input.needs_no_document() {
            self.deferred.push_back(input);
        } else {
            self.dispatch(input);
        }
        while !self.is_waiting() {
            let Some(input) = self.deferred.pop_front() else {
                break;
            };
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
            Input::UnseenFound(found) => self.unseen_found(found),
            Input::Settled(news) => self.settled(news),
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
            | Input::UnseenFound(_)
            | Input::Settled(_)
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
            Body::Asking(..) | Body::Reloading(_) | Body::Over(_) => None,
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
            Ok(ClientFrame::Awareness(update)) => self.cursor(id, &update),
            Ok(ClientFrame::Join(_)) => self.close(id, CloseReason::Invalid),
            Err(error) => self.bad_frame(id, &error),
        }
    }

    fn allow(&mut self, account: UserId, allowance: Allowance) {
        match allowance {
            Allowance::Everything => self.allowances.remove(&account),
            Allowance::KnownClients | Allowance::Reading => {
                self.allowances.insert(account, allowance)
            }
        };
    }

    fn settled(&mut self, news: SettleNews) {
        self.settling.ended(news, self.now, &self.settings.policy);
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
        let unchanged = std::mem::take(&mut self.unchanged_edits);
        let unchanged = unchanged.into_iter().map(|(ticket, _)| ticket);
        for ticket in self.log.slot().clear().into_iter().chain(unchanged) {
            self.answer(ticket, Err(EditRefused::Ended(why)));
        }
        for input in std::mem::take(&mut self.deferred) {
            self.turn_away(input, why);
        }
        self.out.push(Output::Evict);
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
            // The level comes with `Enter`, which is still to come.
            peers::Stage::Reserved { .. } => return,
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
