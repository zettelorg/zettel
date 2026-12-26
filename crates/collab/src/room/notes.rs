//! Text that was deleted unseen and is not on the page again yet.
//!
//! While the page of whoever wrote it is open, the editor there puts it back, at the right place and
//! with its formatting. If it does not do so in time, the server does.

use std::collections::HashSet;
use std::ops::Range;
use std::time::{Duration, Instant};

use zettel_api::UserId;
use zettel_doc::engine::{ClientId, Erased};

use crate::slot::{Note, NoteChange, NoteKey};

#[derive(Debug, Clone)]
pub(crate) struct OpenNote {
    pub(crate) note: Note,
    /// Who deleted it. Not known after a restart.
    pub(crate) deleted_by: Option<UserId>,
    /// When the server does it instead. The ten seconds begin when the edit is stored that deleted the
    /// text, because nobody hears of it before.
    due: Option<Instant>,
    /// The server could not either, because the page is full.
    is_stuck: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Notes(Vec<OpenNote>);

impl Notes {
    /// The notes that the database has. Their ten seconds begin again.
    pub(crate) fn loaded(notes: &[Note], due: Instant) -> Self {
        let mut loaded = Self::default();
        for note in notes {
            loaded.add(note.clone(), None);
            loaded.start(note.key, due);
        }
        loaded
    }

    /// Its time does not run yet.
    pub(crate) fn add(&mut self, note: Note, deleted_by: Option<UserId>) {
        self.0.push(OpenNote {
            note,
            deleted_by,
            due: None,
            is_stuck: false,
        });
    }

    /// It is stored now, and the editor of its author hears of it.
    pub(crate) fn start(&mut self, key: NoteKey, due: Instant) {
        let mut open = self.0.iter_mut().filter(|open| open.note.key == key);
        if let Some(open) = open.next() {
            open.due.get_or_insert(due);
        }
    }

    pub(crate) fn len(&self) -> usize {
        self.0.len()
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether somebody may still put one of them back. Those for which there is no room stay in the
    /// database, and the room can go.
    pub(crate) fn is_waiting(&self) -> bool {
        self.0.iter().any(|open| !open.is_stuck)
    }

    pub(crate) fn has_client(&self, client: ClientId) -> bool {
        self.0.iter().any(|open| open.note.key.client == client)
    }

    /// The editor of this client can no longer do it.
    pub(crate) fn hand_over(&mut self, client: ClientId, now: Instant) {
        let theirs = self
            .0
            .iter_mut()
            .filter(|open| open.note.key.client == client);
        theirs.for_each(|open| open.due = Some(now));
    }

    pub(crate) fn hand_over_all(&mut self, now: Instant) {
        self.0.iter_mut().for_each(|open| open.due = Some(now));
    }

    /// Takes out of the notes of this client the characters with these clocks, which are on the page
    /// again. Nobody else's notes are looked at.
    pub(crate) fn settle(&mut self, client: ClientId, arrived: &[Range<u64>]) -> Vec<NoteChange> {
        self.change(|note| note.key.client == client && note.text.take_out(arrived))
    }

    /// What this client has lost.
    pub(crate) fn of(&self, client: ClientId) -> impl Iterator<Item = &Note> {
        let notes = self.0.iter().map(|open| &open.note);
        notes.filter(move |note| note.key.client == client)
    }

    /// Changes notes, and gives up those without any text left. `change` says whether it did
    /// something.
    fn change(&mut self, change: impl Fn(&mut Note) -> bool) -> Vec<NoteChange> {
        let mut changes = Vec::new();
        self.0.retain_mut(|open| {
            if !change(&mut open.note) {
                return true;
            }
            let is_left = !open.note.text.text.is_empty();
            changes.push(if is_left {
                NoteChange::Keep(open.note.clone())
            } else {
                NoteChange::Forget(open.note.key)
            });
            is_left
        });
        changes
    }

    pub(crate) fn forget(&mut self, keys: &HashSet<NoteKey>) -> Vec<NoteChange> {
        let gone = self.0.extract_if(.., |open| keys.contains(&open.note.key));
        gone.map(|open| NoteChange::Forget(open.note.key)).collect()
    }

    pub(crate) fn is_touched_by(&self, erased: &Erased) -> bool {
        self.0.iter().any(|open| erased.touches(&open.note.text))
    }

    /// Takes out what somebody has deleted by name although it was gone already.
    pub(crate) fn erase(&mut self, erased: &Erased) -> Vec<NoteChange> {
        self.change(|note| note.text.erase(erased))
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
