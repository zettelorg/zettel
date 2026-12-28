//! The browser's half of the socket, as honest browsers do it.

use std::collections::{BTreeMap, VecDeque};
use std::ops::Range;

use bytes::Bytes;
use y_octo::merge_updates_v1;
use zettel_api::{AccessLevel, BodyPoint, EditRefusal, PageServerMessage};
use zettel_collab::frames::{ClientFrame, DocumentFrame, LogFrame, Rescue, ServerFrame};
use zettel_collab::{
    AfterClose, CloseReason, History, OriginalUpdate, PeerId, StoredBody, StoredUpdate,
};
use zettel_doc::engine::lib0::{Reader, write_uint};
use zettel_doc::engine::{Applied, ClientId, DocEngine, UnseenText};

use crate::support::editor::{Editor, Shown};
use crate::support::{client, load};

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
    /// Updates that have arrived at the server, of those it has sent on this socket.
    pub(crate) arrived: u32,
    /// It was told that its edits are not taken. It goes on reading.
    pub(crate) is_refused: bool,
    pub(crate) up: VecDeque<Bytes>,
    pub(crate) down: VecDeque<Down>,
    /// What its guard has put back last.
    pub(crate) rescued: Option<String>,
    pub(crate) guard: Guard,
    /// Text of its own that it knows to be lost, and has not put back.
    missing: Vec<UnseenText>,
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
            arrived: 0,
            is_refused: false,
            up: VecDeque::new(),
            down: VecDeque::new(),
            rescued: None,
            guard: Guard::Works,
            missing: Vec::new(),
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
        self.buffer.push(Own {
            bytes,
            words,
            rescues: Vec::new(),
            clock,
            number: None,
        });
    }

    /// What its editor wrote by itself when it took a mark from elsewhere. It sends that like its own edits.
    fn tidy(&mut self, updates: Vec<Vec<u8>>) {
        for bytes in updates {
            self.change(Vec::new(), |_| bytes);
        }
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
        if matches!(self.link, Link::Live(_)) && !self.is_refused {
            self.send_from(self.unsettled.len() - 1);
        }
    }

    /// The words of the update that arrives at the server now.
    pub(crate) fn arrives(&mut self) -> (u32, Vec<String>) {
        self.arrived += 1;
        let number = Some(self.arrived);
        let own = self.unsettled.iter().find(|own| own.number == number);
        (
            self.arrived,
            own.map(|own| own.words.clone()).unwrap_or_default(),
        )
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
        self.arrived = 0;
        self.is_refused = false;
        self.up.clear();
        self.down.clear();
        self.unsettled.iter_mut().for_each(|own| own.number = None);
    }

    pub(crate) fn receive(&mut self, down: Down, fresh_client: u64) -> Result<Effects, String> {
        let frame = match down {
            Down::Close(why) => return self.closed(why, fresh_client),
            Down::Frame(frame) => ServerFrame::decode(&frame).map_err(|e| e.to_string())?,
        };
        match frame {
            ServerFrame::Log(log) => Ok(self.log(&log)),
            ServerFrame::Document(document) => Ok(self.document(&document, fresh_client)),
            ServerFrame::Message(message) => self.message(message, fresh_client),
            ServerFrame::Awareness(_) => Ok(Effects::default()),
        }
    }

    fn log(&mut self, log: &LogFrame) -> Effects {
        let lost = self.lost_in(log);
        for entry in &log.entries {
            let tidied = self.editor.receive(entry.as_bytes());
            self.tidy(tidied);
        }
        self.point = Some(log.through);
        let mut effects = Effects::default();
        let is_stored = |own: &mut Own| own.number.is_some_and(|number| number <= log.received);
        while let Some(own) = self.unsettled.pop_front_if(is_stored) {
            effects.confirmed.extend(own.words);
        }
        let can_edit = self.level >= AccessLevel::Edit && !self.is_refused;
        if self.guard != Guard::Sleeps && can_edit {
            lost.iter().for_each(|text| self.put_back(text));
        } else {
            self.missing.extend(lost);
        }
        effects
    }

    /// Undoes its last text that was lost, and does it again.
    pub(crate) fn do_again(&mut self) -> bool {
        let Some(lost) = self.missing.pop() else {
            return false;
        };
        let named: Vec<_> = lost
            .clocks
            .iter()
            .flat_map(|range| [range.start, range.end - range.start])
            .collect();
        let mut deletion = vec![0, 1];
        write_uint(&mut deletion, self.client);
        write_uint(&mut deletion, lost.clocks.len() as u64);
        named
            .into_iter()
            .for_each(|number| write_uint(&mut deletion, number));
        let name = format!("r{}-{}", self.client, lost.clock());
        self.change(Vec::new(), |_| deletion);
        self.change(Vec::new(), |editor| editor.add_block(0, &name, &lost.text));
        if let Some(own) = self.buffer.last_mut() {
            own.rescues = lost.clocks;
        }
        true
    }

    /// Its own text that dies unseen in these entries, as the guard of a browser reads it from Yjs.
    fn lost_in(&self, log: &LogFrame) -> Vec<UnseenText> {
        let everything = StoredUpdate::from_log(self.editor.everything().into());
        let mut page = load(&StoredBody {
            snapshot: None,
            log: vec![everything],
        });
        let mut lost: Vec<UnseenText> = Vec::new();
        for entry in &log.entries {
            let update = entry.as_bytes();
            let (found, erased) = match page.apply_update(update, writer(update)).unwrap() {
                Applied::Unchanged { erased } => (Vec::new(), erased),
                Applied::Changed { unseen, erased, .. } => (unseen, erased),
            };
            lost.iter_mut().for_each(|text| {
                text.erase(&erased);
            });
            let own = found.into_iter();
            lost.extend(own.filter(|text| text.client == client(self.client)));
        }
        lost.retain(|text| !text.text.is_empty());
        self.as_shown(&lost)
    }

    /// The same, but in pieces as the page shows them: a sentence with whatever was typed into it since.
    /// Another text begins where a letter is in between that is not lost.
    fn as_shown(&self, lost: &[UnseenText]) -> Vec<UnseenText> {
        let mut shown: Vec<UnseenText> = Vec::new();
        for letters in self.editor.named_letters() {
            let mut goes_on = false;
            for (client, clock, letter) in letters {
                let is_in = |text: &&UnseenText| text.clocks.iter().any(|c| c.contains(&clock));
                let from = lost.iter().find(is_in).filter(|_| client == self.client);
                let Some(from) = from else {
                    goes_on = false;
                    continue;
                };
                if !goes_on {
                    shown.push(UnseenText {
                        text: String::new(),
                        clocks: Vec::new(),
                        ..from.clone()
                    });
                }
                goes_on = true;
                if let Some(text) = shown.last_mut() {
                    text.text.push(letter);
                    match text.clocks.last_mut() {
                        Some(clocks) if clocks.end == clock => clocks.end += 1,
                        Some(_) | None => text.clocks.push(clock..clock + 1),
                    }
                }
            }
        }
        shown
    }

    /// Its text goes into the copy of the block that it was in, or into a new block that is named after
    /// it. What the server has put back already is left alone.
    fn put_back(&mut self, lost: &UnseenText) {
        let blocks = self.editor.blocks();
        let name = format!("r{}-{}", self.client, lost.clock());
        // Not "r100-10" for "r100-1". The server numbers a name that is taken: "r100-1.1".
        let is_named = |id: &str| id.split('.').next() == Some(name.as_str());
        let is_back = |shown: &Shown| is_named(&shown.id) && shown.text.contains(&lost.text);
        if blocks.iter().any(is_back) {
            return;
        }
        let mut text = lost.text.clone();
        match self.guard {
            Guard::SendsPart => text.truncate(text.len() / 2),
            Guard::Lies => text = "nothing of the kind".to_owned(),
            Guard::Works | Guard::Sleeps | Guard::DiesAfterClaim => {}
        }
        if text.is_empty() {
            return;
        }
        let copy = blocks
            .iter()
            .position(|shown| Some(&shown.id) == lost.block.as_ref());
        // These words were saved long ago. If they do not arrive, that is no excuse.
        self.change(Vec::new(), |editor| match copy {
            Some(index) => editor.type_in(index, true, &text),
            None => editor.add_block(0, &name, &text),
        });
        if let Some(own) = self.buffer.last_mut() {
            own.rescues = named_as(&lost.clocks);
        }
        self.rescued = Some(text);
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
        let tidied = self.editor.receive(document.update.as_bytes());
        self.tidy(tidied);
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
            PageServerMessage::Refused { reason, .. } => match reason {
                // The panel shows them, and they are sent again if this changes.
                EditRefusal::NotAllowed => self.is_refused = true,
                // The socket is closed next. The page keeps nothing that it cannot send.
                EditRefusal::DocumentFull => return Ok(self.start_fresh(fresh)),
                EditRefusal::UpdateTooLarge | EditRefusal::Invalid | EditRefusal::Paused => {
                    return Err(format!("an honest edit was refused: {reason:?}"));
                }
            },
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
        if why == CloseReason::Busy {
            return Err("an honest browser was turned away because of others".to_owned());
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

/// A page can name what it puts back piece by piece, as it reads. Or it joins what was typed in one go,
/// although something was typed into it since: then only newer letters are in between.
fn named_as(clocks: &[Range<u64>]) -> Vec<Range<u64>> {
    if clocks.iter().map(|range| range.end).max().unwrap_or(0) % 2 == 0 {
        return clocks.to_vec();
    }
    // Each with the place of its last piece.
    let mut joined: Vec<(Range<u64>, usize)> = Vec::new();
    for (at, range) in clocks.iter().enumerate() {
        let goes_on = |(before, last): &&mut (Range<u64>, usize)| {
            let between = &clocks[*last + 1..at];
            before.end == range.start && between.iter().all(|newer| newer.start >= range.end)
        };
        match joined.iter_mut().find(goes_on) {
            Some(before) => *before = (before.0.start..range.end, at),
            None => joined.push((range.clone(), at)),
        }
    }
    joined.into_iter().map(|(range, _)| range).collect()
}

fn clocks_in(state_vector: &[u8]) -> BTreeMap<u64, u64> {
    let mut reader = Reader::new(state_vector);
    let clients = reader.uint().unwrap();
    let entry = |_| (reader.uint().unwrap(), reader.uint().unwrap());
    (0..clients).map(entry).collect()
}

/// The client that an update writes under: how many clients, how many structs, and then the first
/// client. Anybody, if it only deletes.
fn writer(update: &[u8]) -> ClientId {
    let mut reader = Reader::new(update);
    let clients = reader.uint().unwrap();
    let _structs = reader.uint().unwrap();
    client(if clients == 0 {
        0
    } else {
        reader.uint().unwrap()
    })
}
