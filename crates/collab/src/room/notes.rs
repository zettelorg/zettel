//! Text that was deleted unseen and is not on the page again yet.
//!
//! While the page of whoever wrote it is open, the editor there puts it back, at the right place and
//! with its formatting. If it does not do so in time, the server does.

use std::time::{Duration, Instant};

use zettel_api::UserId;
use zettel_doc::engine::{ClientId, UnseenText};

use crate::slot::NoteKey;

#[derive(Debug, Clone)]
pub(crate) struct Note {
    pub(crate) text: UnseenText,
    /// Who deleted it. Not known after a restart.
    pub(crate) deleted_by: Option<UserId>,
    due: Instant,
}

#[derive(Debug, Default)]
pub(crate) struct Notes(Vec<Note>);

impl Notes {
    pub(crate) fn add(&mut self, text: UnseenText, deleted_by: Option<UserId>, due: Instant) {
        self.0.push(Note {
            text,
            deleted_by,
            due,
        });
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn has_client(&self, client: ClientId) -> bool {
        self.0.iter().any(|note| note.text.client == client)
    }

    /// The editor of this client can no longer do it.
    pub(crate) fn hand_over(&mut self, client: ClientId, now: Instant) {
        let theirs = self.0.iter_mut().filter(|note| note.text.client == client);
        theirs.for_each(|note| note.due = now);
    }

    pub(crate) fn hand_over_all(&mut self, now: Instant) {
        self.0.iter_mut().for_each(|note| note.due = now);
    }

    /// Settles the notes whose text the client has just added again. `new` is the text of its update
    /// that the document did not have: a browser may also just repeat an old update. Each piece of
    /// it settles one note.
    pub(crate) fn settle(&mut self, client: ClientId, mut new: String) -> Vec<NoteKey> {
        let mut settled = Vec::new();
        self.0.retain(|note| {
            let is_theirs = note.text.client == client;
            let found = is_theirs.then(|| new.find(&note.text.text)).flatten();
            if let Some(start) = found {
                new.replace_range(start..start + note.text.text.len(), "\0");
                settled.push(NoteKey::from(&note.text));
            }
            found.is_none()
        });
        settled
    }

    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.0.iter().map(|note| note.due).min()
    }

    pub(crate) fn take_due(&mut self, now: Instant) -> Vec<Note> {
        self.0.extract_if(.., |note| note.due <= now).collect()
    }

    /// There was no way to put these back now. They are tried again.
    pub(crate) fn postpone(&mut self, notes: Vec<Note>, now: Instant, by: Duration) {
        let due = now + by;
        self.0
            .extend(notes.into_iter().map(|note| Note { due, ..note }));
    }
}
