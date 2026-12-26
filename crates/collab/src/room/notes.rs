//! Text that was deleted unseen and is not on the page again yet.
//!
//! While the page of whoever wrote it is open, the editor there puts it back, at the right place and
//! with its formatting. If it does not do so in time, the server does.

use std::time::{Duration, Instant};

use zettel_api::UserId;
use zettel_doc::engine::{ClientId, Erased};

use crate::frames::Rescue;
use crate::slot::{Note, NoteChange, NoteKey};

/// Stands where text was taken out of a string, so that what is left does not run together. No editor
/// writes it.
pub(crate) const GAP: &str = "\0";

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

    /// Which notes of this client an update answers. `added` is the text that it brings and that has a
    /// place on the page. Text alone proves nothing: whoever has lost an "a" may be typing "banana".
    /// So either the browser has named the characters that it puts back, or the text is in the block
    /// that is named after the note, which `is_in_place` tells.
    pub(crate) fn answered(
        &self,
        client: ClientId,
        mut added: String,
        rescue: Option<&Rescue>,
        is_in_place: impl Fn(&Note) -> bool,
    ) -> Vec<NoteKey> {
        let mut answered = Vec::new();
        let theirs = self.0.iter().map(|open| &open.note);
        for note in theirs.filter(|note| note.key.client == client) {
            // What was added once can answer one note.
            let Some(start) = added.find(&note.text.text) else {
                continue;
            };
            let is_named = rescue.is_some_and(|rescue| rescue.covers(&note.text.clocks));
            if is_named || is_in_place(note) {
                added.replace_range(start..start + note.text.text.len(), GAP);
                answered.push(note.key);
            }
        }
        answered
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
        let mut changes = Vec::new();
        if erased.is_empty() {
            return changes;
        }
        self.0.retain_mut(|open| {
            if open.note.text.erase(erased) {
                let is_left = !open.note.text.text.is_empty();
                changes.push(match is_left {
                    true => NoteChange::Keep(open.note.clone()),
                    false => NoteChange::Forget(open.note.key),
                });
                return is_left;
            }
            true
        });
        changes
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
