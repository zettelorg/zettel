//! A server that is made of the real room, a made-up database and a made-up network.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint, UserId};
use zettel_collab::frames::{ClientFrame, LogFrame, ServerFrame};
use zettel_collab::{
    Batch, CatchUp, CloseReason, EditRefused, EditTicket, Entering, Have, History, Input,
    OriginalUpdate, Output, PeerId, Plan, Policy, Position, Reserve, Room, SaveResult, SettleNews,
    SettleWish, SnapshotNews, StartOverResult, StateVector, StoredUpdate, UnseenQuestion,
    fresh_document,
};
use zettel_doc::engine::{
    ClientId, DocEngine, Edit, Element, MessageLimits, NodePath, OctoEngine, TextRun,
};

use super::browser::{Browser, Down, Link};
use super::oracle::Oracle;
use super::steps::Commit;
use crate::support::db::Db;
use crate::support::editor::Editor;
use crate::support::fragile::Fragile;
use crate::support::{account, client, config, lines, person, settings};

/// Whoever attacks. The browsers belong to accounts 0 and 1, two each.
pub(crate) const MALLORY: u128 = 66;
const BROWSERS: usize = 4;
/// Entries in one frame of a catch-up.
const LOG_PAGE: usize = 3;

pub(crate) type Checked = Result<(), String>;

/// Something the room has asked for and that takes time.
#[derive(Debug)]
enum Work {
    Reload,
    FindUnseen(UnseenQuestion),
    Settle(SettleWish),
    StartOver(BodyPoint),
}

/// A batch on its way through the database.
struct Saving {
    batch: Arc<Batch>,
    /// What the room will hear, once the commit has ended.
    ended: Option<SaveResult>,
}

/// A socket on the server's side, before the room sends to it.
#[derive(Debug, Clone, Copy)]
enum Joining {
    /// It has a place. Its access is checked next.
    Reserved,
    /// It has got the log up to here.
    Reading(BodyPoint),
}

pub(crate) struct World {
    pub(crate) now: Instant,
    pub(crate) db: Db,
    backup: Option<Db>,
    lives: u128,
    is_down: bool,
    room: Option<Room<Fragile>>,
    pub(crate) browsers: Vec<Browser>,
    /// What each account may do.
    levels: BTreeMap<u128, AccessLevel>,
    joining: BTreeMap<PeerId, Joining>,
    /// Sockets that are broken without the server knowing.
    broken: VecDeque<PeerId>,
    saving: Option<Saving>,
    work: VecDeque<Work>,
    /// Words that the API writes, by the ticket that is not answered yet.
    api: BTreeMap<EditTicket, String>,
    pub(crate) oracle: Oracle,
    next_peer: u64,
    next_client: u64,
    /// How often what happened. A test that never gets anywhere finds nothing.
    pub(crate) counts: BTreeMap<&'static str, u32>,
    /// What went in and out of the room, to read after a failure.
    pub(crate) trace: Vec<String>,
}

impl World {
    pub(crate) fn new() -> Self {
        let browsers =
            (0..BROWSERS).map(|index| Browser::new(index as u128 / 2, 100 + index as u64));
        Self {
            now: Instant::now(),
            db: Db::new(),
            backup: None,
            lives: 1,
            is_down: false,
            room: None,
            browsers: browsers.collect(),
            levels: BTreeMap::new(),
            joining: BTreeMap::new(),
            broken: VecDeque::new(),
            saving: None,
            work: VecDeque::new(),
            api: BTreeMap::new(),
            oracle: Oracle::default(),
            next_peer: 0,
            next_client: 1_000,
            counts: BTreeMap::new(),
            trace: Vec::new(),
        }
    }

    pub(crate) fn count(&mut self, what: &'static str) {
        *self.counts.entry(what).or_default() += 1;
    }

    /// Everybody is on the page, which has two blocks.
    pub(crate) fn begin(&mut self) -> Checked {
        for who in 0..self.browsers.len() {
            while !matches!(self.browsers[who].link, Link::Live(_)) {
                self.join(who)?;
                while !self.browsers[who].down.is_empty() {
                    self.down(who)?;
                }
            }
        }
        Ok(())
    }

    pub(crate) fn fresh_client(&mut self) -> u64 {
        self.next_client += 1;
        self.next_client
    }

    pub(crate) fn fresh_peer(&mut self) -> PeerId {
        self.next_peer += 1;
        PeerId(self.next_peer)
    }

    fn level_of(&self, who: u128) -> AccessLevel {
        self.levels.get(&who).copied().unwrap_or(AccessLevel::Edit)
    }

    /// Everything that the database keeps, on the page or in a note.
    fn stored_text(&self) -> String {
        let page = lines(&self.db.document().tree().unwrap()).join("\n");
        let notes = self.db.notes.values().map(|note| note.text.as_str());
        [page.as_str()]
            .into_iter()
            .chain(notes)
            .collect::<Vec<_>>()
            .join("\n")
    }

    // ── The room ────────────────────────────────────────────────────────────────────────────

    /// Opens the page if it is not. `false` while the database does not answer.
    pub(crate) fn open(&mut self) -> bool {
        if self.room.is_none() && !self.is_down {
            let policy = Policy {
                many_clients: 3,
                too_many_clients: 5,
                tail_rows: 4,
                snapshot_log_rows: 6,
                batch_rows: 5,
                ..Policy::default()
            };
            let id = ClientId::random();
            let body = self.db.open_body();
            let room = Room::open(body, id, settings(policy), self.now);
            self.room = Some(room.expect("a page that was stored can be loaded"));
        }
        self.room.is_some()
    }

    pub(crate) fn input(&mut self, input: Input) -> Checked {
        let Some(room) = &mut self.room else {
            return Ok(());
        };
        self.trace.push(format!("  in: {}", read_input(&input)));
        for output in room.handle(input, self.now) {
            self.trace
                .push(format!("    out: {}", read_output(&output)));
            self.output(output)?;
        }
        Ok(())
    }

    fn output(&mut self, output: Output) -> Checked {
        self.count(match &output {
            Output::Send { .. } => "frames",
            Output::Close { .. } => "closed",
            Output::JoinGap(_) => "join gaps",
            Output::Ready => "ready",
            Output::Settle(_) => "settled",
            Output::NewClient(_) => "clients",
            Output::Strike(_) => "strikes",
            Output::PutBack { .. } => "put back",
            Output::FindUnseen(_) => "unseen",
            Output::Answer { .. } => "answers",
            Output::Reload(_) => "reloads",
            Output::Unreadable(_) => "unreadable",
            Output::StartOver { .. } => "started over",
            Output::Evict => "evicted",
        });
        match output {
            Output::Send { to, frame } => self.send(&to, &frame),
            Output::Close { peer, why } => {
                self.joining.remove(&peer);
                self.push(peer, Down::Close(why));
                Ok(())
            }
            Output::JoinGap(peer) => self.read_log(peer),
            Output::Settle(wish) => {
                self.work.push_back(Work::Settle(wish));
                Ok(())
            }
            Output::Strike(who) if who != account(MALLORY) => {
                Err("somebody honest broke the document".to_owned())
            }
            Output::FindUnseen(question) => {
                self.work.push_back(Work::FindUnseen(question));
                Ok(())
            }
            Output::Answer { ticket, result } => self.answered(ticket, result),
            Output::Reload(_) => {
                self.work.push_back(Work::Reload);
                Ok(())
            }
            Output::Unreadable(error) => Err(format!("the page cannot be read: {error}")),
            Output::StartOver { from, .. } => {
                self.work.push_back(Work::StartOver(from));
                Ok(())
            }
            Output::Evict => self.evict(),
            Output::Ready | Output::Strike(_) | Output::NewClient(_) | Output::PutBack { .. } => {
                Ok(())
            }
        }
    }

    fn evict(&mut self) -> Checked {
        let is_unsaved = self
            .room
            .as_ref()
            .is_some_and(|room| !room.slot().is_empty());
        if is_unsaved || self.browsers.iter().any(|browser| self.is_known(browser)) {
            return Err("a room went with something in it".to_owned());
        }
        self.leave_room();
        Ok(())
    }

    /// Whether the server has a socket that the browser still uses. One that is about to be closed
    /// does not count.
    fn is_known(&self, browser: &Browser) -> bool {
        let closing = |down: &Down| matches!(down, Down::Close(_));
        browser.peer().is_some() && !browser.down.iter().any(closing)
    }

    fn leave_room(&mut self) {
        self.room = None;
        self.work.clear();
        self.saving = None;
        self.joining.clear();
        self.broken.clear();
        self.api.clear();
    }

    /// The rule that everything follows from: whatever is sent is stored.
    fn send(&mut self, to: &[PeerId], bytes: &Bytes) -> Checked {
        let frame = ServerFrame::decode(bytes).map_err(|error| error.to_string())?;
        match &frame {
            ServerFrame::Log(log) => self.check_log(to, log)?,
            ServerFrame::Document(document) => {
                // Whoever has everything that is stored learns nothing new from it.
                let mut reader = Editor::new(1);
                reader.receive(&self.db.document().diff(&[0]).unwrap());
                let before = reader.clocks();
                reader.receive(document.update.as_bytes());
                if reader.clocks() != before || !self.db.has_point(document.through) {
                    return Err("a document was sent that is not stored".to_owned());
                }
            }
            ServerFrame::Message(_) | ServerFrame::Awareness(_) => {}
        }
        for peer in to {
            self.push(*peer, Down::Frame(bytes.clone()));
        }
        Ok(())
    }

    fn check_log(&self, to: &[PeerId], log: &LogFrame) -> Checked {
        if !self.db.has_point(log.through) {
            return Err(format!(
                "nothing is stored at {:?}",
                Position::from(log.through)
            ));
        }
        let is_stored = |entry: &StoredUpdate| {
            let mut history = self.db.history();
            history.any(|(_, row)| row.data == entry.as_bytes())
        };
        if !log.entries.iter().all(is_stored) {
            return Err("an entry was sent that is not stored".to_owned());
        }
        let text = self.stored_text();
        for browser in self
            .browsers
            .iter()
            .filter(|b| b.peer().is_some_and(|p| to.contains(&p)))
        {
            let is_confirmed = |number: Option<u32>| number.is_some_and(|n| n <= log.received);
            let confirmed = browser
                .unsettled
                .iter()
                .filter(|own| is_confirmed(own.number));
            let mut document = self.db.document();
            for own in confirmed {
                let again = document.apply_update(&own.bytes, client(browser.client));
                if again != Ok(zettel_doc::engine::Applied::Unchanged) {
                    return Err(format!(
                        "confirmed and not stored: {:?} in {text:?}",
                        own.words
                    ));
                }
            }
        }
        Ok(())
    }

    fn push(&mut self, peer: PeerId, down: Down) {
        let mut browsers = self.browsers.iter_mut();
        if let Some(browser) = browsers.find(|browser| browser.peer() == Some(peer)) {
            browser.down.push_back(down);
        }
    }

    // ── Joining ─────────────────────────────────────────────────────────────────────────────

    /// A browser connects, or its join gets one step further.
    pub(crate) fn join(&mut self, who: usize) -> Checked {
        match self.browsers[who].link {
            Link::Down => self.reserve(who),
            Link::Joining(peer) => self.go_on(who, peer),
            Link::Live(_) => Ok(()),
        }
    }

    fn reserve(&mut self, who: usize) -> Checked {
        if !self.open() {
            return Ok(());
        }
        let peer = self.fresh_peer();
        let browser = &mut self.browsers[who];
        browser.flush();
        browser.link = Link::Joining(peer);
        let (id, account) = (client(browser.client), browser.who);
        self.joining.insert(peer, Joining::Reserved);
        self.reserve_as(peer, id, account)
    }

    pub(crate) fn reserve_as(&mut self, peer: PeerId, id: ClientId, who: u128) -> Checked {
        let stored_owner: Option<UserId> = self.db.owners.get(&id).copied();
        self.input(Input::Reserve(Reserve {
            peer,
            client: id,
            person: person(who),
            stored_owner,
        }))
    }

    fn go_on(&mut self, who: usize, peer: PeerId) -> Checked {
        if self.is_down {
            return Ok(());
        }
        match self.joining.get(&peer) {
            Some(Joining::Reserved) => self.start_catch_up(who, peer),
            Some(Joining::Reading(at)) => {
                let (at, level) = (*at, self.level_of(self.browsers[who].who));
                self.joining.remove(&peer);
                // It stays known, in case that the room sends it back to the table.
                let have = Have::Through(at);
                self.input(Input::Enter(Entering { peer, level, have }))
            }
            None => Ok(()),
        }
    }

    fn start_catch_up(&mut self, who: usize, peer: PeerId) -> Checked {
        let point = self.browsers[who].point;
        let any = point.unwrap_or_else(|| self.db.point(self.db.last()));
        match self.db.view(any).catch_up(point) {
            CatchUp::After(_) => {
                self.joining.insert(peer, Joining::Reading(any));
                self.read_log(peer)
            }
            CatchUp::Document(history) => {
                self.count(match history {
                    History::NothingToSay => "documents",
                    History::Restored => "documents, restored",
                    History::NotKnown => "documents, not known",
                });
                self.enter_with_document(who, peer, history)
            }
            CatchUp::OtherGeneration => {
                self.push(peer, Down::Close(CloseReason::StartedOver));
                self.joining.remove(&peer);
                self.input(Input::Leave(peer))
            }
        }
    }

    fn enter_with_document(&mut self, who: usize, peer: PeerId, history: History) -> Checked {
        self.joining.remove(&peer);
        let level = self.level_of(self.browsers[who].who);
        let state_vector = StateVector::new(self.browsers[who].editor.state_vector().into());
        let have = Have::Document {
            state_vector,
            history,
        };
        self.input(Input::Enter(Entering { peer, level, have }))
    }

    /// Sends a page of the log straight from the table.
    fn read_log(&mut self, peer: PeerId) -> Checked {
        let mut browsers = self.browsers.iter();
        let Some(who) = browsers.position(|browser| browser.peer() == Some(peer)) else {
            return Ok(());
        };
        let at = match self.joining.get(&peer) {
            Some(Joining::Reading(at)) => *at,
            Some(Joining::Reserved) | None => self.sent_through(who),
        };
        let from = Position::from(at).seq.get() + 1;
        if from <= self.db.last() && !self.db.rows.contains_key(&from) {
            // It was cleaned away in the meantime.
            return self.enter_with_document(who, peer, History::NotKnown);
        }
        let rows: Vec<_> = self.db.rows.range(from..).take(LOG_PAGE).collect();
        let entries = rows
            .iter()
            .map(|(_, row)| StoredUpdate::from_log(row.data.clone()));
        let entries: Vec<_> = entries.collect();
        let through = rows.last().map_or(at, |(seq, _)| self.db.point(**seq));
        self.joining.insert(peer, Joining::Reading(through));
        if entries.is_empty() {
            return Ok(());
        }
        let received = 0;
        let frame = ServerFrame::Log(LogFrame {
            through,
            received,
            entries,
        });
        self.send(&[peer], &frame.encode())
    }

    /// Up to where a socket has been sent the log, counting what is still on its way.
    fn sent_through(&self, who: usize) -> BodyPoint {
        let browser = &self.browsers[who];
        let on_its_way = browser.down.iter().rev().find_map(|down| match down {
            Down::Frame(frame) => match ServerFrame::decode(frame) {
                Ok(ServerFrame::Log(log)) => Some(log.through),
                Ok(_) | Err(_) => None,
            },
            Down::Close(_) => None,
        });
        on_its_way
            .or(browser.point)
            .expect("it entered with a point")
    }

    // ── Saving ──────────────────────────────────────────────────────────────────────────────

    pub(crate) fn take(&mut self) {
        let slot = self.room.as_ref().map(Room::slot);
        if let (None, Some(batch)) = (&self.saving, slot.and_then(|slot| slot.freeze())) {
            self.saving = Some(Saving { batch, ended: None });
        }
    }

    pub(crate) fn commit(&mut self, commit: Commit) -> Checked {
        let Some(saving) = self.saving.as_mut().filter(|saving| saving.ended.is_none()) else {
            return Ok(());
        };
        let commit = if self.is_down { Commit::Failed } else { commit };
        saving.ended = Some(match commit {
            Commit::Stored => self.db.save(&saving.batch, self.db.epoch),
            Commit::StoredUnheard => {
                self.db.save(&saving.batch, self.db.epoch);
                SaveResult::Unclear
            }
            Commit::LostUnheard => SaveResult::Unclear,
            Commit::Failed => SaveResult::Failed,
            Commit::Locked => SaveResult::Locked,
        });
        let is_stored = saving.ended == Some(SaveResult::Saved);
        self.count(if is_stored {
            "saves"
        } else {
            "saves that failed"
        });
        if self.saving.as_ref().and_then(|saving| saving.ended) == Some(SaveResult::Conflict) {
            return Err("two entries with one number".to_owned());
        }
        self.oracle.check_saved(&self.stored_text())
    }

    pub(crate) fn hear(&mut self) -> Checked {
        let Some(result) = self.saving.as_ref().and_then(|saving| saving.ended) else {
            return Ok(());
        };
        let saving = self.saving.take();
        saving.map_or(Ok(()), |saving| {
            self.input(Input::Saved(saving.batch.ended(result)))
        })
    }

    pub(crate) fn save(&mut self) -> Checked {
        self.take();
        self.commit(Commit::Stored)?;
        self.hear()
    }

    // ── What the room asks for ──────────────────────────────────────────────────────────────

    /// Does the next piece of work. `false` if there is none, or if the database is away.
    pub(crate) fn work(&mut self) -> Result<bool, String> {
        if self.is_down {
            return Ok(false);
        }
        let Some(work) = self.work.pop_front() else {
            return Ok(false);
        };
        match work {
            Work::Reload => {
                let (body, client) = (self.db.open_body(), ClientId::random());
                self.input(Input::Reloaded { body, client })?;
            }
            Work::FindUnseen(question) => {
                let found = question.answer(&self.db.content());
                self.input(Input::UnseenFound(found))?;
            }
            Work::Settle(wish) => self.settle(wish)?,
            Work::StartOver(from) => self.start_over(from)?,
        }
        Ok(true)
    }

    fn settle(&mut self, wish: SettleWish) -> Checked {
        let news = if wish.snapshot {
            self.db.compact();
            let bytes = self.db.snapshot.as_ref().map_or(0, Bytes::len);
            SnapshotNews::Stored { bytes }
        } else {
            SnapshotNews::None
        };
        self.db.projected = wish.through.get();
        if wish.revision {
            self.db.revised = Some(wish.through.get());
        }
        let ours = self
            .room
            .as_ref()
            .and_then(|room| room.state_vector_at(room.stored()));
        let stored = self.db.document().state_vector().unwrap();
        if ours.is_some_and(|ours| ours.as_bytes() != stored) {
            return Err("the room's document is not what is stored".to_owned());
        }
        self.input(Input::Settled(SettleNews::Done(news)))
    }

    fn start_over(&mut self, from: BodyPoint) -> Checked {
        let tree = self.db.document().tree().unwrap();
        let fresh = fresh_document::<OctoEngine>(&tree, ClientId::random(), config());
        let is_done = self
            .db
            .start_over(from, fresh.map_err(|error| error.to_string())?);
        if !is_done {
            return Err("an entry was stored while the page started over".to_owned());
        }
        self.oracle.check_saved(&self.stored_text())?;
        self.input(Input::StartedOver(StartOverResult::Done))
    }

    // ── Everybody else ──────────────────────────────────────────────────────────────────────

    pub(crate) fn api(&mut self, at: usize, is_possible: bool) -> Checked {
        if !self.open() {
            return Ok(());
        }
        let word = self.oracle.word();
        // Until it is answered, nothing is promised.
        self.oracle.given_up.insert(word.clone());
        let ticket = EditTicket(self.next_peer * 1_000 + self.api.len() as u64);
        self.next_peer += 1;
        self.api.insert(ticket, word.clone());
        let plan = Plan::new(move |tree, _| {
            let insert = |index, text: &str| Edit::Insert {
                parent: NodePath::ROOT,
                index,
                nodes: vec![
                    Element::new("textBlock")
                        .with_child(TextRun::new(text))
                        .into(),
                ],
            };
            let index = at.min(tree.children.len());
            let last = if is_possible { index } else { 1_000 };
            Ok(vec![insert(index, &word), insert(last, "-")])
        });
        let author = account(9);
        self.input(Input::Edit {
            plan,
            author,
            ticket,
        })
    }

    fn answered(&mut self, ticket: EditTicket, result: Result<BodyPoint, EditRefused>) -> Checked {
        let Some(word) = self.api.remove(&ticket) else {
            return Err("an edit was answered twice".to_owned());
        };
        if let Ok(point) = result {
            if !self.db.has_point(point) {
                return Err("an edit was answered before it was stored".to_owned());
            }
            self.oracle.given_up.remove(&word);
            self.oracle.saved.insert(word);
            return self.oracle.check_saved(&self.stored_text());
        }
        Ok(())
    }

    pub(crate) fn set_level(&mut self, who: usize, level: AccessLevel) -> Checked {
        let who = self.browsers[who].who;
        self.levels.insert(who, level);
        let theirs = self.browsers.iter().filter(|browser| browser.who == who);
        let peers: Vec<_> = theirs.filter_map(Browser::peer).collect();
        for peer in peers {
            self.input(Input::Level { peer, level })?;
        }
        Ok(())
    }

    pub(crate) fn allow_everybody(&mut self) -> Checked {
        for who in 0..self.browsers.len() {
            self.set_level(who, AccessLevel::Edit)?;
        }
        Ok(())
    }

    pub(crate) fn up(&mut self, who: usize) -> Checked {
        let Some(peer) = self.browsers[who].peer() else {
            return Ok(());
        };
        let Some(frame) = self.browsers[who].up.pop_front() else {
            return Ok(());
        };
        self.input(Input::Frame { peer, frame })
    }

    pub(crate) fn down(&mut self, who: usize) -> Checked {
        let Some(down) = self.browsers[who].down.pop_front() else {
            return Ok(());
        };
        let fresh = self.fresh_client();
        let was_joining = matches!(self.browsers[who].link, Link::Joining(_));
        let before = self.browsers[who].peer();
        let effects = self.browsers[who].receive(down, fresh, &self.oracle.deleted)?;
        self.oracle.note(&effects);
        if effects.was_restored {
            self.count("told of a restored page");
        }
        for (what, words) in [
            ("offered", &effects.offered),
            ("confirmed", &effects.confirmed),
        ] {
            words.iter().for_each(|_| self.count(what));
        }
        let browser = &self.browsers[who];
        if browser.peer().is_none() {
            self.broken.extend(before);
        }
        if was_joining && matches!(browser.link, Link::Live(_)) {
            self.check_nothing_forgotten(who)?;
        }
        Ok(())
    }

    /// From `ready` on, a browser shows nothing that the server lacks without knowing it.
    fn check_nothing_forgotten(&self, who: usize) -> Checked {
        let browser = &self.browsers[who];
        let unsaved: BTreeSet<_> = browser.unsaved_words().collect();
        let stored = self.stored_text();
        let shown = browser.editor.text();
        let mut settled = self
            .oracle
            .typed
            .iter()
            .filter(|word| !unsaved.contains(word));
        let forgotten = settled.find(|word| {
            shown.contains(word.as_str())
                && !stored.contains(word.as_str())
                && !self.oracle.deleted.contains(*word)
        });
        forgotten.map_or(Ok(()), |word| {
            Err(format!("{word} is gone and nobody was told"))
        })
    }

    pub(crate) fn disconnect(&mut self, who: usize) {
        self.broken.extend(self.browsers[who].peer());
        self.browsers[who].disconnect();
    }

    pub(crate) fn everybody_leaves(&mut self) -> Checked {
        (0..self.browsers.len()).for_each(|who| self.disconnect(who));
        while !self.broken.is_empty() {
            self.notice()?;
        }
        Ok(())
    }

    pub(crate) fn sync(&mut self, who: usize) -> Checked {
        self.browsers[who].flush();
        while !self.browsers[who].up.is_empty() {
            self.up(who)?;
        }
        self.save()?;
        while !self.browsers[who].down.is_empty() {
            self.down(who)?;
        }
        Ok(())
    }

    pub(crate) fn notice(&mut self) -> Checked {
        let peer = self.broken.pop_front();
        peer.map_or(Ok(()), |peer| {
            self.joining.remove(&peer);
            self.input(Input::Leave(peer))
        })
    }

    pub(crate) fn wait(&mut self, time: Duration) -> Checked {
        let end = self.now + time;
        for _ in 0..1_000 {
            let deadline = self.room.as_ref().and_then(Room::next_deadline);
            let Some(deadline) = deadline.filter(|deadline| *deadline <= end) else {
                self.now = end;
                return Ok(());
            };
            self.now = self.now.max(deadline);
            self.input(Input::Deadline)?;
        }
        Err("the room wakes up all the time".to_owned())
    }

    /// The process is gone, at whatever point it was. A commit that had not ended never does: the next
    /// server takes the epoch first.
    pub(crate) fn crash(&mut self) {
        self.count("crashes");
        self.lives += 1;
        self.db.take_over(self.lives);
        self.leave_room();
        self.browsers.iter_mut().for_each(Browser::disconnect);
    }

    pub(crate) fn set_down(&mut self, is_down: bool) {
        self.is_down = is_down;
    }

    pub(crate) fn compact(&mut self) {
        if !self.is_down {
            self.db.compact();
        }
    }

    pub(crate) fn clean(&mut self) {
        if !self.is_down {
            self.db.clean();
        }
    }

    pub(crate) fn back_up(&mut self) {
        self.backup = Some(self.db.clone());
    }

    /// Somebody puts an earlier state back, and starts the server again.
    pub(crate) fn restore(&mut self) {
        let Some(backup) = self.backup.clone() else {
            return;
        };
        self.db = backup;
        self.crash();
        let browsers = self.browsers.iter();
        let unsaved = browsers.flat_map(Browser::unsaved_words).cloned().collect();
        self.oracle.restored(&self.stored_text(), &unsaved);
    }

    /// A socket of an attacker, who has the right to edit. It has gone right after its frame.
    pub(crate) fn attack(&mut self, id: u64, update: Vec<u8>) -> Checked {
        if !self.open() || self.is_down {
            return Ok(());
        }
        let peer = self.fresh_peer();
        self.reserve_as(peer, client(id), MALLORY)?;
        let have = Have::Through(self.db.point(self.db.last()));
        let level = AccessLevel::Edit;
        self.input(Input::Enter(Entering { peer, level, have }))?;
        let update = OriginalUpdate::new(update.into());
        let frame = ClientFrame::Update(update).encode();
        self.input(Input::Frame { peer, frame })?;
        self.broken.push_back(peer);
        Ok(())
    }

    // ── The end ─────────────────────────────────────────────────────────────────────────────

    fn is_quiet(&self) -> bool {
        let is_settled = |browser: &Browser| {
            matches!(browser.link, Link::Live(_))
                && browser.unsettled.is_empty()
                && browser.up.is_empty()
                && browser.down.is_empty()
        };
        let room = self.room.as_ref();
        self.browsers.iter().all(is_settled)
            && self.work.is_empty()
            && self.broken.is_empty()
            && self.db.notes.is_empty()
            && room.is_some_and(|room| room.slot().is_empty() && !room.is_waiting())
    }

    /// Everything works again, and everybody stays until nothing is left to do.
    pub(crate) fn finish(&mut self) -> Checked {
        self.set_down(false);
        self.allow_everybody()?;
        for _ in 0..200 {
            for who in 0..self.browsers.len() {
                self.join(who)?;
                self.sync(who)?;
            }
            self.commit(Commit::LostUnheard)?;
            self.hear()?;
            self.save()?;
            while self.work()? {}
            self.notice()?;
            if self.is_quiet() {
                return self.check_end();
            }
            self.wait(Duration::from_secs(1))?;
        }
        Err("it never comes to rest".to_owned())
    }

    fn check_end(&self) -> Checked {
        let tree = self.db.document().tree().unwrap();
        let stored = lines(&tree).join("\n");
        for browser in &self.browsers {
            let shown = browser.editor.text();
            if shown != stored {
                return Err(format!("shown {shown:?}, stored {stored:?}"));
            }
        }
        self.oracle.check_all(&stored)
    }
}

/// For the trace: frames in words, and nothing that is long and says little.
fn read_input(input: &Input) -> String {
    if let Input::Frame { peer, frame } = input {
        let frame = ClientFrame::decode(frame, &MessageLimits::default());
        format!("{peer:?} {frame:?}")
    } else if let Input::Saved(outcome) = input {
        format!("{:?}", outcome.result())
    } else if let Input::Reloaded { .. } = input {
        "Reloaded".to_owned()
    } else {
        format!("{input:?}")
    }
}

fn read_output(output: &Output) -> String {
    if let Output::Send { to, frame } = output {
        format!("{to:?} {:?}", ServerFrame::decode(frame))
    } else {
        format!("{output:?}")
    }
}
