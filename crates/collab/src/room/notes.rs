//! Text that was deleted unseen and is not on the page again yet.
//!
//! While the page of whoever wrote it is open, the editor there puts it back, at the right place and
//! with its formatting. If it does not do so in time, the server does.

use std::time::{Duration, Instant};

use zettel_api::UserId;
use zettel_doc::engine::ClientId;

use crate::slot::{Note, NoteKey};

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

    /// Settles the notes whose text the client has just added again. `new` is the text of its update
    /// that the document did not have: a browser may also just repeat an old update. Each piece of
    /// it settles one note.
    pub(crate) fn settle(&mut self, client: ClientId, mut new: String) -> Vec<NoteKey> {
        let mut settled = Vec::new();
        self.0.retain(|open| {
            let is_theirs = open.note.key.client == client;
            let found = is_theirs.then(|| new.find(&open.note.text.text)).flatten();
            if let Some(start) = found {
                new.replace_range(start..start + open.note.text.text.len(), "\0");
                settled.push(open.note.key);
            }
            found.is_none()
        });
        settled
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
