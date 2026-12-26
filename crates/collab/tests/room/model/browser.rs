//! The browser's half of the socket, as honest browsers do it.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::ops::Range;

use bytes::Bytes;
use y_octo::merge_updates_v1;
use zettel_api::{AccessLevel, BodyPoint, EditRefusal, PageServerMessage};
use zettel_collab::frames::{ClientFrame, DocumentFrame, LogFrame, Rescue, ServerFrame};
use zettel_collab::{AfterClose, CloseReason, History, OriginalUpdate, PeerId};
use zettel_doc::engine::lib0::Reader;

use crate::support::editor::{Editor, Shown};

/// What is on its way to a browser.
#[derive(Debug, Clone)]
pub(crate) enum Down {
    Frame(Bytes),
    Close(CloseReason),
}

/// An update of its own that it does not know to be stored.
#[derive(Debug, Clone)]
pub(crate) struct Own {
    pub(crate) bytes: Vec<u8>,
    pub(crate) words: Vec<String>,
    /// What of its own it puts back, by the clocks that the text had.
    rescues: Vec<Range<u64>>,
    /// How much it had written before.
    clock: u64,
    /// On the socket of now.
    pub(crate) number: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Link {
    Down,
    /// It has sent its Join and waits for `ready`.
    Joining(PeerId),
    Live(PeerId),
}

/// What a browser does when somebody else has deleted its text unseen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Guard {
    /// It says what it puts back, and does.
    Works,
    /// It does nothing.
    Sleeps,
    /// It says so, and is gone before the text is sent.
    DiesAfterClaim,
    /// It says all, and sends a part.
    SendsPart,
    /// It says so, and sends something else.
    Lies,
}

/// A word that it has typed, and the clock that its first character got.
#[derive(Debug, Clone)]
struct Typed {
    word: String,
    clock: u64,
}

/// What an event means for the words that somebody has typed.
#[derive(Debug, Default)]
pub(crate) struct Effects {
    /// It was told that these are saved.
    pub(crate) confirmed: Vec<String>,
    /// These were shown for copying, because they will not be saved.
    pub(crate) offered: Vec<String>,
    /// It was told that its page has text that the server lost.
    pub(crate) was_restored: bool,
}

pub(crate) struct Browser {
    pub(crate) who: u128,
    pub(crate) client: u64,
    pub(crate) editor: Editor,
    pub(crate) point: Option<BodyPoint>,
    pub(crate) link: Link,
    /// What it shows as its level.
    pub(crate) level: AccessLevel,
    /// Edits that it collects before it sends them as one.
    buffer: Vec<Own>,
    pub(crate) unsettled: VecDeque<Own>,
    sent: u32,
    pub(crate) up: VecDeque<Bytes>,
    pub(crate) down: VecDeque<Down>,
    /// Everything that was typed under this client id and not deleted here.
    typed: Vec<Typed>,
    pub(crate) guard: Guard,
    /// Its page is gone, and what it was about to send with it.
    pub(crate) is_dead: bool,
}

impl Browser {
    pub(crate) fn new(who: u128, client: u64) -> Self {
        Self {
            who,
            client,
            editor: Editor::new(client),
            point: None,
            link: Link::Down,
            level: AccessLevel::View,
            buffer: Vec::new(),
            unsettled: VecDeque::new(),
            sent: 0,
            up: VecDeque::new(),
            down: VecDeque::new(),
            typed: Vec::new(),
            guard: Guard::Works,
            is_dead: false,
        }
    }

    pub(crate) fn peer(&self) -> Option<PeerId> {
        match self.link {
            Link::Down => None,
            Link::Joining(peer) | Link::Live(peer) => Some(peer),
        }
    }

    fn own_clock(&self) -> u64 {
        self.editor.clocks().get(&self.client).copied().unwrap_or(0)
    }

    /// Makes a change with its own editor.
    pub(crate) fn change(&mut self, words: Vec<String>, make: impl FnOnce(&Editor) -> Vec<u8>) {
        let clock = self.own_clock();
        let bytes = make(&self.editor);
        // The characters are the last thing in the update that a clock counts, but for the id of a new
        // block.
        self.buffer.push(Own {
            bytes,
            words,
            rescues: Vec::new(),
            clock,
            number: None,
        });
    }

    /// Types a word into a block that is there.
    pub(crate) fn type_in(&mut self, index: usize, at_end: bool, word: &str) {
        let clock = self.own_clock();
        self.remember(word, clock);
        let words = vec![word.to_owned()];
        self.change(words, |editor| editor.type_in(index, at_end, word));
    }

    pub(crate) fn add_block(&mut self, index: usize, id: &str, word: &str) {
        // The element and its text come first.
        let clock = self.own_clock() + 2;
        self.remember(word, clock);
        let words = vec![word.to_owned()];
        self.change(words, |editor| editor.add_block(index, id, word));
    }

    fn remember(&mut self, word: &str, clock: u64) {
        let word = word.to_owned();
        self.typed.push(Typed { word, clock });
    }

    /// Whether it has edits that are not known to be stored, sent or not. Not all have words in them.
    pub(crate) fn has_unsent(&self) -> bool {
        !self.buffer.is_empty() || !self.unsettled.is_empty()
    }

    /// Everything it has typed that is not known to be stored.
    pub(crate) fn unsaved_words(&self) -> impl Iterator<Item = &String> {
        self.unsettled
            .iter()
            .chain(&self.buffer)
            .flat_map(|own| &own.words)
    }

    /// Joins what it has collected into one update, and sends that if it may.
    pub(crate) fn flush(&mut self) {
        if self.buffer.is_empty() {
            return;
        }
        let parts = std::mem::take(&mut self.buffer);
        let bytes = match &parts[..] {
            [one] => one.bytes.clone(),
            several => {
                let several: Vec<_> = several.iter().map(|own| own.bytes.as_slice()).collect();
                merge_updates_v1(several).unwrap().encode_v1().unwrap()
            }
        };
        self.unsettled.push_back(Own {
            bytes,
            clock: parts[0].clock,
            rescues: parts.iter().flat_map(|own| own.rescues.clone()).collect(),
            words: parts.into_iter().flat_map(|own| own.words).collect(),
            number: None,
        });
        if matches!(self.link, Link::Live(_)) {
            self.send_from(self.unsettled.len() - 1);
        }
    }

    fn send_from(&mut self, first: usize) {
        for own in self.unsettled.iter_mut().skip(first) {
            self.sent += 1;
            own.number = Some(self.sent);
            if !own.rescues.is_empty() {
                let rescue = Rescue::new(own.rescues.clone()).unwrap();
                self.up.push_back(ClientFrame::Rescue(rescue).encode());
                if self.guard == Guard::DiesAfterClaim {
                    self.is_dead = true;
                    return;
                }
            }
            let update = OriginalUpdate::new(own.bytes.clone().into());
            self.up.push_back(ClientFrame::Update(update).encode());
        }
    }

    /// The connection is gone. What was on its way is lost.
    pub(crate) fn disconnect(&mut self) {
        self.link = Link::Down;
        self.sent = 0;
        self.up.clear();
        self.down.clear();
        self.unsettled.iter_mut().for_each(|own| own.number = None);
    }

    /// `deleted` are the words that somebody has deleted on purpose. A real guard reads that from the
    /// update.
    pub(crate) fn receive(
        &mut self,
        down: Down,
        fresh_client: u64,
        deleted: &BTreeSet<String>,
    ) -> Result<Effects, String> {
        let frame = match down {
            Down::Close(why) => return self.closed(why, fresh_client),
            Down::Frame(frame) => ServerFrame::decode(&frame).map_err(|e| e.to_string())?,
        };
        match frame {
            ServerFrame::Log(log) => Ok(self.log(&log, deleted)),
            ServerFrame::Document(document) => Ok(self.document(&document, fresh_client)),
            ServerFrame::Message(message) => self.message(message, fresh_client),
            ServerFrame::Awareness(_) => Ok(Effects::default()),
        }
    }

    fn log(&mut self, log: &LogFrame, deleted: &BTreeSet<String>) -> Effects {
        let before = self.editor.blocks();
        for entry in &log.entries {
            self.editor.receive(entry.as_bytes());
        }
        self.point = Some(log.through);
        let mut effects = Effects::default();
        let is_stored = |own: &mut Own| own.number.is_some_and(|number| number <= log.received);
        while let Some(own) = self.unsettled.pop_front_if(is_stored) {
            effects.confirmed.extend(own.words);
        }
        if self.guard != Guard::Sleeps && self.level >= AccessLevel::Edit {
            self.rescue(before, deleted);
        }
        effects
    }

    /// The guard: its own text that somebody has just deleted unseen goes into the copy of the block that
    /// it was in, or into a new block that is named after it. What the server has put back already is
    /// left alone.
    fn rescue(&mut self, before: Vec<Shown>, deleted: &BTreeSet<String>) {
        let now = self.editor.text();
        for block in before {
            let is_lost = |typed: &&Typed| {
                let word = &typed.word;
                block.text.contains(word) && !now.contains(word) && !deleted.contains(word)
            };
            let mut lost: Vec<_> = self.typed.iter().filter(is_lost).cloned().collect();
            lost.sort_by_key(|typed| block.text.find(&typed.word));
            if !lost.is_empty() {
                self.put_back(&block.id, &lost);
            }
        }
    }

    fn put_back(&mut self, block: &str, lost: &[Typed]) {
        let mut text: String = lost.iter().map(|typed| typed.word.as_str()).collect();
        match self.guard {
            Guard::SendsPart => text.truncate(text.len() / 2),
            Guard::Lies => text = "nothing of the kind".to_owned(),
            Guard::Works | Guard::Sleeps | Guard::DiesAfterClaim => {}
        }
        let clock = self.own_clock();
        let copy = self
            .editor
            .blocks()
            .iter()
            .position(|shown| shown.id == block);
        // These words were saved long ago. If they do not arrive, that is no excuse.
        let words = Vec::new();
        let start = if let Some(index) = copy {
            self.change(words, |editor| editor.type_in(index, true, &text));
            clock
        } else {
            let id = format!("r{}-{}", self.client, lost[0].clock);
            self.change(words, |editor| editor.add_block(0, &id, &text));
            clock + 2
        };
        let clocks = |typed: &Typed| typed.clock..typed.clock + typed.word.len() as u64;
        if let Some(own) = self.buffer.last_mut() {
            own.rescues = lost.iter().map(clocks).collect();
        }
        // From now on, this is the text that it guards.
        if matches!(self.guard, Guard::Works | Guard::DiesAfterClaim) {
            let mut clock = start;
            for moved in lost {
                self.remember(&moved.word, clock);
                clock += moved.word.len() as u64;
            }
        }
    }

    fn document(&mut self, document: &DocumentFrame, fresh_client: u64) -> Effects {
        let forgotten = match document.history {
            History::NothingToSay => false,
            History::Restored => true,
            History::NotKnown => self.has_more_than(document.state_vector.as_bytes()),
        };
        if forgotten {
            let mut effects = self.start_fresh(fresh_client);
            effects.was_restored = true;
            return effects;
        }
        self.editor.receive(document.update.as_bytes());
        self.point = Some(document.through);
        Effects::default()
    }

    /// Whether it holds anything that the server lacks, but for its own unsettled edits.
    fn has_more_than(&self, state_vector: &[u8]) -> bool {
        let theirs = clocks_in(state_vector);
        let mut unsettled = self.unsettled.iter().chain(&self.buffer);
        let settled = unsettled.next().map_or(self.own_clock(), |own| own.clock);
        let mut own = self.editor.clocks().into_iter();
        own.any(|(client, clock)| {
            let clock = if client == self.client {
                settled
            } else {
                clock
            };
            clock > theirs.get(&client).copied().unwrap_or(0)
        })
    }

    fn message(&mut self, message: PageServerMessage, fresh: u64) -> Result<Effects, String> {
        match message {
            PageServerMessage::Ready { level } => {
                self.level = level;
                if let Link::Joining(peer) = self.link {
                    self.link = Link::Live(peer);
                    self.send_from(0);
                }
            }
            PageServerMessage::Level { level } => self.level = level,
            PageServerMessage::Refused { reason, .. } => {
                if reason != EditRefusal::NotAllowed {
                    return Err(format!("an honest edit was refused: {reason:?}"));
                }
                return Ok(self.start_fresh(fresh));
            }
            PageServerMessage::Storage { .. } => {}
        }
        Ok(Effects::default())
    }

    fn closed(&mut self, why: CloseReason, fresh_client: u64) -> Result<Effects, String> {
        self.disconnect();
        if why == CloseReason::ClientIdTaken {
            // Only the older of two sockets gets this, and its browser has left it.
            return Err("an honest browser lost its client id".to_owned());
        }
        match why.after() {
            AfterClose::Reconnect => Ok(Effects::default()),
            AfterClose::StartFresh => Ok(self.start_fresh(fresh_client)),
            AfterClose::Stop => Err(format!("an honest browser was closed: {why:?}")),
        }
    }

    /// Gives up the document. What was not saved is shown for copying.
    fn start_fresh(&mut self, client: u64) -> Effects {
        let offered = self.unsaved_words().cloned().collect();
        *self = Self {
            guard: self.guard,
            ..Self::new(self.who, client)
        };
        Effects {
            offered,
            ..Effects::default()
        }
    }
}

fn clocks_in(state_vector: &[u8]) -> BTreeMap<u64, u64> {
    let mut reader = Reader::new(state_vector);
    let clients = reader.uint().unwrap();
    let entry = |_| (reader.uint().unwrap(), reader.uint().unwrap());
    (0..clients).map(entry).collect()
}
