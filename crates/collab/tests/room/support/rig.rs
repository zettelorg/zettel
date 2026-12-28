//! One room, and somebody who does what it asks for.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use zettel_api::{AccessLevel, PageServerMessage};
use zettel_collab::frames::{ClientFrame, LogFrame, Rescue, ServerFrame};
use zettel_collab::{
    Batch, CloseReason, Entering, Have, History, Input, OriginalUpdate, Output, PeerId, Policy,
    Reserve, Room, SaveResult, Settings, SettleNews, SettleWish, StateVector,
};
use zettel_doc::engine::{AwarenessEntry, AwarenessUpdate, ClientId, DocEngine, OctoEngine};

use super::db::Db;
use super::editor::Editor;
use super::{client, person, settings};

/// The id that the room writes under.
pub(crate) const SERVER: u64 = 5_000_000_000;

pub(crate) struct Rig<E = OctoEngine> {
    pub(crate) db: Db,
    pub(crate) room: Room<E>,
    pub(crate) now: Instant,
    /// Whether questions of the room are answered at once.
    pub(crate) answers: bool,
    frames: BTreeMap<PeerId, Vec<ServerFrame>>,
    pub(crate) closed: Vec<(PeerId, CloseReason)>,
    /// The last job that it wished for.
    wish: Option<SettleWish>,
    /// Everything else it said.
    pub(crate) said: Vec<Output>,
}

/// A browser with a socket.
pub(crate) struct Tab {
    pub(crate) peer: PeerId,
    pub(crate) id: ClientId,
    pub(crate) who: u128,
    pub(crate) editor: Editor,
}

impl Tab {
    pub(crate) fn new(number: u64, who: u128) -> Self {
        Self {
            peer: PeerId(number),
            id: client(number),
            who,
            editor: Editor::new(number),
        }
    }
}

impl Rig {
    pub(crate) fn new() -> Self {
        Self::with(Db::new(), Policy::default())
    }

    pub(crate) fn with(db: Db, policy: Policy) -> Self {
        Self::open(db, policy)
    }
}

impl<E: DocEngine> Rig<E> {
    pub(crate) fn open(db: Db, policy: Policy) -> Self {
        Self::with_settings(db, settings(policy))
    }

    pub(crate) fn with_settings(db: Db, settings: Settings) -> Self {
        let now = Instant::now();
        let room = Room::open(db.open_body(), client(SERVER), settings, now).unwrap();
        Self {
            db,
            room,
            now,
            answers: true,
            frames: BTreeMap::new(),
            closed: Vec::new(),
            wish: None,
            said: Vec::new(),
        }
    }

    pub(crate) fn input(&mut self, input: Input) {
        for output in self.room.handle(input, self.now) {
            self.output(output);
        }
    }

    fn output(&mut self, output: Output) {
        if let Output::Send { to, frame } = &output {
            let frame = ServerFrame::decode(frame).unwrap();
            for peer in to {
                self.frames.entry(*peer).or_default().push(frame.clone());
            }
        } else if let Output::Close { peer, why } = output {
            self.closed.push((peer, why));
        } else {
            if let Output::Settle(wish) = output {
                self.wish = Some(wish);
            }
            let is_reload = matches!(output, Output::Reload(_));
            self.said.push(output);
            if is_reload && self.answers {
                self.answer_reload();
            }
        }
    }

    /// Says how the last job to settle has ended.
    pub(crate) fn settled(&mut self, news: SettleNews) {
        let wish = self.wish.unwrap();
        self.input(Input::Settled(wish, news));
    }

    pub(crate) fn answer_reload(&mut self) {
        let body = self.db.open_body();
        let client = client(SERVER + 1);
        self.input(Input::Reloaded { body, client });
    }

    /// Lets time pass, with every deadline on the way.
    pub(crate) fn wait(&mut self, time: Duration) {
        let end = self.now + time;
        while let Some(deadline) = self.room.next_deadline().filter(|at| *at <= end) {
            assert!(deadline >= self.now, "a deadline in the past");
            self.now = deadline;
            self.input(Input::Deadline);
            let next = self.room.next_deadline();
            assert!(
                next.is_none_or(|next| next > deadline),
                "it wakes up for nothing"
            );
        }
        self.now = end;
    }

    pub(crate) fn reserve(&mut self, tab: &Tab) {
        self.input(Input::Reserve(Reserve {
            peer: tab.peer,
            client: tab.id,
            person: person(tab.who),
            stored_owner: self.db.owners.get(&tab.id).copied(),
        }));
    }

    pub(crate) fn enter(&mut self, tab: &Tab, level: AccessLevel) {
        let have = Have::Document {
            state_vector: StateVector::new(tab.editor.state_vector().into()),
            history: History::NothingToSay,
        };
        let peer = tab.peer;
        self.input(Input::Enter(Entering { peer, level, have }));
    }

    /// Opens a tab with the right to edit.
    pub(crate) fn join(&mut self, number: u64, who: u128) -> Tab {
        let mut tab = Tab::new(number, who);
        self.reserve(&tab);
        self.enter(&tab, AccessLevel::Edit);
        self.read(&mut tab);
        tab
    }

    pub(crate) fn send(&mut self, tab: &Tab, update: Vec<u8>) {
        let frame = ClientFrame::Update(OriginalUpdate::new(update.into())).encode();
        self.frame(tab, frame);
    }

    /// Says what the next update puts back.
    pub(crate) fn rescue(&mut self, tab: &Tab, clocks: Vec<Range<u64>>) {
        let rescue = Rescue::new(clocks).unwrap();
        self.frame(tab, ClientFrame::Rescue(rescue).encode());
    }

    pub(crate) fn frame(&mut self, tab: &Tab, frame: Bytes) {
        let peer = tab.peer;
        self.input(Input::Frame { peer, frame });
    }

    pub(crate) fn cursor(&mut self, tab: &Tab, clock: u64, state: Option<&str>) {
        let entry = AwarenessEntry::new(tab.id, clock, state.map(str::to_owned)).unwrap();
        let entries = vec![entry];
        let frame = ClientFrame::Awareness(AwarenessUpdate { entries });
        self.frame(tab, frame.encode());
    }

    /// Hands out the next batch.
    pub(crate) fn freeze(&self) -> Arc<Batch> {
        self.room.slot().freeze(self.now).unwrap()
    }

    /// Saves one batch and tells the room.
    pub(crate) fn save(&mut self) {
        let batch = self.freeze();
        let result = self.db.save(&batch, self.db.epoch);
        assert_eq!(result, SaveResult::Saved);
        self.input(Input::Saved(batch.ended(result)));
    }

    pub(crate) fn save_all(&mut self) {
        while !self.room.slot().is_empty() {
            self.save();
        }
    }

    pub(crate) fn has_unsaved(&self) -> bool {
        !self.room.slot().is_empty()
    }

    /// The frames that came for this socket since the last time.
    pub(crate) fn take(&mut self, peer: PeerId) -> Vec<ServerFrame> {
        self.frames.remove(&peer).unwrap_or_default()
    }

    /// The same, for its editor to apply.
    pub(crate) fn read(&mut self, tab: &mut Tab) -> Vec<ServerFrame> {
        let frames = self.take(tab.peer);
        for frame in &frames {
            match frame {
                ServerFrame::Log(log) => {
                    for entry in &log.entries {
                        tab.editor.receive(entry.as_bytes());
                    }
                }
                ServerFrame::Document(document) => {
                    tab.editor.receive(document.update.as_bytes());
                }
                ServerFrame::Message(_) | ServerFrame::Awareness(_) => {}
            }
        }
        frames
    }

    pub(crate) fn why_closed(&self, tab: &Tab) -> Option<CloseReason> {
        let mut closed = self.closed.iter();
        closed
            .find(|(peer, _)| *peer == tab.peer)
            .map(|(_, why)| *why)
    }

    pub(crate) fn text(&self) -> Vec<String> {
        super::lines(&self.db.document().tree().unwrap())
    }
}

pub(crate) fn logs(frames: &[ServerFrame]) -> Vec<&LogFrame> {
    let logs = frames.iter().filter_map(|frame| match frame {
        ServerFrame::Log(log) => Some(log),
        ServerFrame::Awareness(_) | ServerFrame::Document(_) | ServerFrame::Message(_) => None,
    });
    logs.collect()
}

pub(crate) fn messages(frames: &[ServerFrame]) -> Vec<PageServerMessage> {
    let messages = frames.iter().filter_map(|frame| match frame {
        ServerFrame::Message(message) => Some(*message),
        ServerFrame::Awareness(_) | ServerFrame::Document(_) | ServerFrame::Log(_) => None,
    });
    messages.collect()
}

pub(crate) fn cursors(frames: &[ServerFrame]) -> Vec<Vec<AwarenessEntry>> {
    let cursors = frames.iter().filter_map(|frame| match frame {
        ServerFrame::Awareness(update) => Some(update.entries.clone()),
        ServerFrame::Message(_) | ServerFrame::Document(_) | ServerFrame::Log(_) => None,
    });
    cursors.collect()
}

/// The last number of updates that this socket was told are stored.
pub(crate) fn received(frames: &[ServerFrame]) -> Option<u32> {
    logs(frames).last().map(|log| log.received)
}
