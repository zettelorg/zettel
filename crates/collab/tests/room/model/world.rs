//! A server that is made of the real room, a made-up database and a made-up network.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use zettel_api::{AccessLevel, BodyPoint};
use zettel_collab::frames::{ClientFrame, LogFrame, ServerFrame};
use zettel_collab::{
    Batch, EditTicket, Input, Output, PeerId, Policy, Position, Room, SaveResult, SettleWish,
    StoredUpdate,
};
use zettel_doc::engine::{Applied, ClientId, DocEngine, MessageLimits};

use super::browser::{Browser, Down, Link};
use super::oracle::Oracle;
use crate::support::db::Db;
use crate::support::editor::Editor;
use crate::support::fragile::Fragile;
use crate::support::{account, client, lines, settings};

/// Whoever attacks. The browsers belong to accounts 0 and 1, two each.
pub(crate) const MALLORY: u128 = 66;
const BROWSERS: usize = 4;
/// Entries in one frame of a catch-up.
pub(super) const LOG_PAGE: usize = 3;

pub(crate) type Checked = Result<(), String>;

/// Something the room has asked for and that takes time.
#[derive(Debug)]
pub(super) enum Work {
    Reload,
    Settle(SettleWish),
    StartOver(BodyPoint),
}

/// A batch on its way through the database.
pub(super) struct Saving {
    pub(super) batch: Arc<Batch>,
    /// What the room will hear, once the commit has ended.
    pub(super) ended: Option<SaveResult>,
}

/// A socket on the server's side, before the room sends to it.
#[derive(Debug, Clone, Copy)]
pub(super) enum Joining {
    /// It has a place. Its access is checked next.
    Reserved,
    /// It has got the log up to here.
    Reading(BodyPoint),
}

pub(crate) struct World {
    pub(crate) now: Instant,
    pub(crate) db: Db,
    pub(super) backup: Option<Db>,
    pub(super) lives: u128,
    pub(super) is_down: bool,
    pub(super) room: Option<Room<Fragile>>,
    pub(crate) browsers: Vec<Browser>,
    /// What each account may do.
    pub(super) levels: BTreeMap<u128, AccessLevel>,
    pub(super) joining: BTreeMap<PeerId, Joining>,
    /// Sockets that are broken without the server knowing.
    pub(super) broken: VecDeque<PeerId>,
    pub(super) saving: Option<Saving>,
    /// A batch that the saver has lost, and whose commit is still under way.
    pub(super) late: Option<Arc<Batch>>,
    pub(super) work: VecDeque<Work>,
    /// Words that the API writes, by the ticket that is not answered yet.
    pub(super) api: BTreeMap<EditTicket, String>,
    pub(crate) oracle: Oracle,
    pub(super) next_peer: u64,
    pub(super) next_client: u64,
    /// From how many on the page starts over.
    pub(crate) many_clients: usize,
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
            late: None,
            work: VecDeque::new(),
            api: BTreeMap::new(),
            oracle: Oracle::default(),
            next_peer: 0,
            next_client: 1_000,
            many_clients: 3,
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

    pub(super) fn level_of(&self, who: u128) -> AccessLevel {
        self.levels.get(&who).copied().unwrap_or(AccessLevel::Edit)
    }

    /// Everything that the database keeps, on the page or in a note.
    pub(super) fn stored_text(&self) -> String {
        let page = lines(&self.db.document().tree().unwrap()).join("\n");
        let notes = self.db.notes.values().map(|note| note.text.text.as_str());
        [page.as_str()]
            .into_iter()
            .chain(notes)
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Opens the page if it is not. `false` while the database does not answer.
    pub(crate) fn open(&mut self) -> bool {
        if self.room.is_none() && !self.is_down {
            let policy = Policy {
                many_clients: self.many_clients,
                too_many_clients: self.many_clients + 2,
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

    pub(super) fn output(&mut self, output: Output) -> Checked {
        self.count(match &output {
            Output::Send { .. } => "frames",
            Output::Close { .. } => "closed",
            Output::JoinGap(_) => "join gaps",
            Output::Ready => "ready",
            Output::Settle(_) => "settled",
            Output::NewClient(_) => "clients",
            Output::Strike(_) => "strikes",
            Output::PutBack { .. } => "put back",
            Output::Repeated { .. } => "repeated",
            Output::SaveLost => "found lost",
            Output::Answer { .. } => "answers",
            Output::Reload(_) => "reloads",
            Output::Unreadable(_) => "unreadable",
            Output::StartOver { .. } => "started over",
            Output::Evict => "evicted",
            Output::Over(_) => "over",
            Output::StopReading(_) => "stopped reading",
            Output::ReadAgain(_) => "read again",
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
            Output::Over(_) => {
                self.leave_room();
                Ok(())
            }
            Output::Ready
            | Output::SaveLost
            | Output::Strike(_)
            | Output::NewClient(_)
            | Output::PutBack { .. }
            | Output::StopReading(_)
            | Output::ReadAgain(_)
            | Output::Repeated { .. } => Ok(()),
        }
    }

    pub(super) fn evict(&mut self) -> Checked {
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
    pub(super) fn is_known(&self, browser: &Browser) -> bool {
        let closing = |down: &Down| matches!(down, Down::Close(_));
        browser.peer().is_some() && !browser.down.iter().any(closing)
    }

    pub(super) fn leave_room(&mut self) {
        self.room = None;
        self.work.clear();
        self.saving = None;
        // The next server has another epoch, so this can never be committed.
        self.late = None;
        self.joining.clear();
        self.broken.clear();
        self.api.clear();
    }

    /// The rule that everything follows from: whatever is sent is stored.
    pub(super) fn send(&mut self, to: &[PeerId], bytes: &Bytes) -> Checked {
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

    pub(super) fn check_log(&self, to: &[PeerId], log: &LogFrame) -> Checked {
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
                if !matches!(again, Ok(Applied::Unchanged { .. })) {
                    return Err(format!(
                        "confirmed and not stored: {:?} in {text:?}",
                        own.words
                    ));
                }
            }
        }
        Ok(())
    }

    pub(super) fn push(&mut self, peer: PeerId, down: Down) {
        let mut browsers = self.browsers.iter_mut();
        if let Some(browser) = browsers.find(|browser| browser.peer() == Some(peer)) {
            browser.down.push_back(down);
        }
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
