//! Text that was deleted unseen and is not on the page again yet.
//!
//! While the page of whoever wrote it is open, the editor there puts it back, at the right place and
//! with its formatting. If it does not do so in time, the server does.

use std::ops::Range;
use std::time::{Duration, Instant};

use zettel_api::UserId;
use zettel_doc::engine::{ClientId, Erased, Remains, UnseenText};

use crate::note::{Note, NoteBook, NoteKey, NoteStep};

/// Whose update it was that the text was lost with. What the text costs counts against them, and
/// against nobody else.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Cause {
    /// They deleted a block in which somebody had typed.
    Deletion(UserId),
    /// They typed in a block that somebody else had deleted.
    LateText(UserId),
}

impl Cause {
    pub(crate) fn account(self) -> UserId {
        match self {
            Self::Deletion(account) | Self::LateText(account) => account,
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) struct OpenNote {
    pub(crate) key: NoteKey,
    pub(crate) text: Remains,
    /// Not known after a restart, nor after a conflict.
    pub(crate) cause: Option<Cause>,
    /// When the server does it instead. The ten seconds begin when the edit is stored that deleted the
    /// text, because nobody hears of it before.
    due: Option<Instant>,
    /// The server could not either, because the page is full.
    is_stuck: bool,
    /// It has become shorter since it was stored, so all of it is written again.
    is_changed: bool,
}

/// What some accounts' notes come to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct NotesOf {
    pub(crate) texts: usize,
    pub(crate) bytes: usize,
}

/// What an update does to notes that are open.
#[derive(Debug, Default)]
pub(crate) struct Changed {
    pub(crate) steps: Vec<NoteStep>,
    /// Bytes that are written again because of it.
    pub(crate) rewritten: usize,
}

#[derive(Debug, Default)]
pub(crate) struct Notes(Vec<OpenNote>);

impl Notes {
    /// The notes that the database has. Their ten seconds begin again.
    pub(crate) fn loaded(notes: NoteBook, due: Instant) -> Self {
        let open = |(key, text)| OpenNote {
            key,
            text,
            cause: None,
            due: Some(due),
            is_stuck: false,
            is_changed: false,
        };
        Self(notes.into_notes().map(open).collect())
    }

    /// Its time does not run yet.
    pub(crate) fn add(&mut self, text: UnseenText, cause: Option<Cause>) -> NoteStep {
        let Note { key, text } = Note::from(text);
        let text = Remains::new(text);
        self.0.push(OpenNote {
            key,
            text: text.clone(),
            cause,
            due: None,
            is_stuck: false,
            is_changed: false,
        });
        NoteStep::New(key, text)
    }

    /// Leaves each letter in one note only. Two rooms may have noted the same text, and cut it differently.
    pub(crate) fn separate(&mut self) -> Vec<NoteStep> {
        let mut seen: Vec<(ClientId, Range<u64>)> = Vec::new();
        let mut steps = Vec::new();
        self.0.retain_mut(|open| {
            let client = open.key.client;
            let of_client = seen.iter().filter(|(other, _)| *other == client);
            let mut clocks: Vec<_> = of_client.map(|(_, range)| range.clone()).collect();
            clocks.sort_unstable_by_key(|range| range.start);
            steps.extend(open.take_out(&clocks));
            let left = open.text.among(std::slice::from_ref(&(0..u64::MAX)));
            seen.extend(left.into_iter().map(|range| (client, range)));
            !open.text.is_empty()
        });
        steps
    }

    /// It is stored now, and the editor of its author hears of it.
    pub(crate) fn start(&mut self, key: NoteKey, due: Instant) {
        let mut open = self.0.iter_mut().filter(|open| open.key == key);
        if let Some(open) = open.next() {
            open.due.get_or_insert(due);
            open.is_changed = false;
        }
    }

    pub(crate) fn of_account(&self, account: UserId) -> NotesOf {
        let theirs = self.0.iter();
        let theirs = theirs.filter(|open| open.cause.map(Cause::account) == Some(account));
        theirs.fold(NotesOf::default(), |sum, open| NotesOf {
            texts: sum.texts + 1,
            bytes: sum.bytes + open.held(),
        })
    }

    /// The memory that all of them take besides their texts, which the save slot has as well and counts.
    pub(crate) fn held(&self) -> usize {
        let gone = |open: &OpenNote| open.text.bytes() - open.text.original().bytes();
        let list = self.0.capacity() * size_of::<OpenNote>();
        list + self.0.iter().map(gone).sum::<usize>()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether somebody may still put one of them back. Those for which there is no room stay in the
    /// database, and the room can go.
    pub(crate) fn is_waiting(&self) -> bool {
        self.0.iter().any(|open| !open.is_stuck)
    }

    /// The editor of this client can no longer do it.
    pub(crate) fn hand_over(&mut self, client: ClientId, now: Instant) {
        let theirs = self.0.iter_mut().filter(|open| open.key.client == client);
        theirs.for_each(|open| open.due = Some(now));
    }

    pub(crate) fn hand_over_all(&mut self, now: Instant) {
        self.0.iter_mut().for_each(|open| open.due = Some(now));
    }

    /// What this client has lost.
    pub(crate) fn of(&self, client: ClientId) -> impl Iterator<Item = &Remains> {
        let theirs = self.0.iter().filter(move |open| open.key.client == client);
        theirs.map(|open| &open.text)
    }

    /// Takes out of the notes of this client the characters with these clocks, which are on the page
    /// again. Nobody else's notes are looked at. The clocks are sorted.
    pub(crate) fn settle(&mut self, client: ClientId, arrived: &[Range<u64>]) -> Changed {
        self.take_out(|key| if key.client == client { arrived } else { &[] })
    }

    pub(crate) fn is_touched_by(&self, erased: &Erased) -> bool {
        let mut open = self.0.iter();
        open.any(|open| {
            let clocks = erased.clocks(open.key.client);
            erased.touches(open.text.original()) && !open.text.among(clocks).is_empty()
        })
    }

    /// Takes out what somebody has deleted by name although it was gone already.
    pub(crate) fn erase(&mut self, erased: &Erased) -> Changed {
        self.take_out(|key| erased.clocks(key.client))
    }

    /// Gives up those without any text left.
    fn take_out<'a>(&mut self, clocks: impl Fn(NoteKey) -> &'a [Range<u64>]) -> Changed {
        let mut changed = Changed::default();
        self.0.retain_mut(|open| {
            let was_changed = open.is_changed;
            let Some(step) = open.take_out(clocks(open.key)) else {
                return true;
            };
            changed.steps.push(step);
            if !open.text.is_empty() && !was_changed {
                changed.rewritten += open.text.bytes();
            }
            !open.text.is_empty()
        });
        changed
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.0.iter().filter_map(|open| open.due).min()
    }

    pub(crate) fn take_due(&mut self, now: Instant) -> Vec<OpenNote> {
        self.0
            .extract_if(.., |open| open.due.is_some_and(|due| due <= now))
            .collect()
    }

    /// There was no way to put these back now. They are tried again.
    pub(crate) fn postpone(&mut self, notes: Vec<OpenNote>, now: Instant, by: Duration) {
        let due = Some(now + by);
        self.0.extend(notes.into_iter().map(|open| OpenNote {
            due,
            is_stuck: true,
            ..open
        }));
    }
}

impl OpenNote {
    /// `None` if it has none of these clocks, which are sorted.
    fn take_out(&mut self, clocks: &[Range<u64>]) -> Option<NoteStep> {
        let clocks = self.text.among(clocks);
        if clocks.is_empty() {
            return None;
        }
        self.text.take_out(&clocks);
        if self.text.is_empty() {
            return Some(NoteStep::Gone(self.key));
        }
        self.is_changed = true;
        Some(NoteStep::Less(self.key, clocks))
    }

    /// The save slot and the batch that is out have parts of it too, but for what was taken out only.
    /// The text that a batch writes out is a second one.
    fn held(&self) -> usize {
        size_of::<Self>() + self.text.bytes()
    }
}
