//! Text that was deleted unseen and is not on the page again yet.
//!
//! While the page of whoever wrote it is open, the editor there puts it back, at the right place and
//! with its formatting. If it does not do so in time, the server does.

use std::ops::Range;
use std::time::{Duration, Instant};

use zettel_api::UserId;
use zettel_doc::engine::{ClientId, Erased, UnseenText};

use crate::slot::{Note, NoteChange, NoteKey};

#[derive(Debug, Clone)]
pub(crate) struct OpenNote {
    pub(crate) note: Note,
    /// Who deleted it. Not known after a restart.
    pub(crate) deleted_by: Option<UserId>,
    due: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct Notes(Vec<OpenNote>);

impl Notes {
    /// The notes that the database has. Their ten seconds begin again.
    pub(crate) fn loaded(notes: &[Note], due: Instant) -> Self {
        let mut loaded = Self::default();
        for note in notes {
            loaded.add(note.clone(), None, due);
        }
        loaded
    }

    pub(crate) fn add(&mut self, note: Note, deleted_by: Option<UserId>, due: Instant) {
        self.0.push(OpenNote {
            note,
            deleted_by,
            due,
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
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
        theirs.for_each(|open| open.due = now);
    }

    pub(crate) fn hand_over_all(&mut self, now: Instant) {
        self.0.iter_mut().for_each(|open| open.due = now);
    }

    /// Takes out of the notes of this client what is on the page again: the characters with these
    /// clocks, and the texts that `is_in_place` finds in the block that is named after them. Nobody
    /// else's notes are looked at.
    pub(crate) fn settle(
        &mut self,
        client: ClientId,
        arrived: &[Range<u64>],
        is_in_place: impl Fn(&Note) -> bool,
    ) -> Vec<NoteChange> {
        self.change(|note| {
            let is_theirs = note.key.client == client;
            let has_arrived = is_theirs && note.text.take_out(arrived);
            if is_theirs && !note.text.text.is_empty() && is_in_place(note) {
                note.text.text.clear();
                return true;
            }
            has_arrived
        })
    }

    /// What this client has lost.
    pub(crate) fn texts_of(&self, client: ClientId) -> impl Iterator<Item = &UnseenText> {
        let notes = self.0.iter().map(|open| &open.note);
        let theirs = notes.filter(move |note| note.key.client == client);
        theirs.map(|note| &note.text)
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

    pub(crate) fn forget(&mut self, keys: &[NoteKey]) {
        self.0.retain(|open| !keys.contains(&open.note.key));
    }

    pub(crate) fn is_touched_by(&self, erased: &Erased) -> bool {
        let mut notes = self.0.iter();
        notes.any(|open| open.note.text.clone().erase(erased))
    }

    /// Takes out what somebody has deleted by name although it was gone already.
    pub(crate) fn erase(&mut self, erased: &Erased) -> Vec<NoteChange> {
        if erased.is_empty() {
            return Vec::new();
        }
        self.change(|note| note.text.erase(erased))
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.0.iter().map(|open| open.due).min()
    }

    pub(crate) fn take_due(&mut self, now: Instant) -> Vec<OpenNote> {
        self.0.extract_if(.., |open| open.due <= now).collect()
    }

    /// There was no way to put these back now. They are tried again.
    pub(crate) fn postpone(&mut self, notes: Vec<OpenNote>, now: Instant, by: Duration) {
        let due = now + by;
        self.0
            .extend(notes.into_iter().map(|open| OpenNote { due, ..open }));
    }
}
