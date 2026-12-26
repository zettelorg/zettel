//! Text that somebody deletes without having seen it. It is not lost: the editor of whoever wrote it
//! puts it back, or the room does.

use zettel_api::{EditRefusal, UserId};
use zettel_doc::engine::{ClientId, DocEngine, Fault, UnseenRanges, UnseenText};

use super::io::{Output, ReloadReason};
use super::log::{Along, NewRow};
use super::notes::Note;
use super::reload::Trust;
use super::{Body, Room};
use crate::document::{EditFailure, UnseenQuestion};
use crate::slot::{NoteKey, Origin, PeerId};
use crate::update::OriginalUpdate;

/// An update that is in the document and not in the save slot yet.
#[derive(Debug)]
pub(super) struct Taken {
    pub(super) peer: PeerId,
    pub(super) client: ClientId,
    pub(super) account: UserId,
    pub(super) update: OriginalUpdate,
    pub(super) cleanup: Option<OriginalUpdate>,
    /// What it brings that was not there. Asked for only while a note of this client is open.
    pub(super) new_text: String,
}

fn bytes_of(updates: &[OriginalUpdate]) -> usize {
    updates.iter().map(|update| update.as_bytes().len()).sum()
}

impl<E: DocEngine> Room<E> {
    pub(super) fn ask_for_unseen(&mut self, taken: Taken, ranges: UnseenRanges) {
        let unsaved = self.log.slot().rows().into_iter().map(|row| row.update);
        self.out.push(Output::FindUnseen(UnseenQuestion {
            unsaved: unsaved.collect(),
            update: taken.update.clone(),
            ranges,
            config: self.settings.document.clone(),
        }));
        let body = std::mem::replace(&mut self.body, Body::Reloading(Trust::Room));
        if let Body::Open(document) = body {
            self.body = Body::Asking(document, Box::new(taken));
        }
    }

    pub(super) fn unseen_found(&mut self, found: Result<Vec<UnseenText>, Fault>) {
        let body = std::mem::replace(&mut self.body, Body::Reloading(Trust::Room));
        let (mut document, mut taken) = match body {
            Body::Asking(document, taken) => (document, *taken),
            Body::Open(_) | Body::Reloading(_) | Body::Over(_) => {
                self.body = body;
                return;
            }
        };
        let texts: Vec<UnseenText> = match found {
            Ok(texts) => texts,
            Err(fault) => {
                self.refuse(taken.peer, EditRefusal::Invalid);
                return self.reload(ReloadReason::Fault(fault));
            }
        };
        // What went into a block that is gone is on nobody's page, so it has rescued nothing.
        for dead in texts.iter().filter(|text| text.client == taken.client) {
            taken.new_text = taken.new_text.replacen(&dead.text, "\0", 1);
        }
        let (theirs, ours): (Vec<_>, Vec<_>) = texts
            .into_iter()
            .partition(|text| self.can_rescue(text.client));
        match document.put_back(&ours) {
            Ok(put_back) => {
                self.body = Body::Open(document);
                self.store(taken, put_back, theirs);
            }
            // Without room for the text, it must not be deleted.
            Err(_) => {
                self.refuse(taken.peer, EditRefusal::DocumentFull);
                self.reload(ReloadReason::Undo);
            }
        }
    }

    /// Leaves an update for the next save, together with everything that follows from it.
    pub(super) fn store(
        &mut self,
        taken: Taken,
        put_back: Vec<OriginalUpdate>,
        notes: Vec<UnseenText>,
    ) {
        let Some(server) = self.document().map(|document| document.client()) else {
            return;
        };
        let bytes = bytes_of(&put_back);
        if bytes > 0 {
            let account = taken.account;
            self.out.push(Output::PutBack { account, bytes });
        }
        let by_engine = |update, writer| NewRow {
            update,
            author: None,
            origin: Origin { writer, peer: None },
        };
        let original = NewRow {
            update: taken.update,
            author: Some(taken.account),
            origin: Origin {
                writer: taken.client,
                peer: Some(taken.peer),
            },
        };
        let mut rows = vec![original];
        rows.extend(taken.cleanup.map(|update| by_engine(update, taken.client)));
        rows.extend(put_back.into_iter().map(|update| by_engine(update, server)));

        let client = self.claims.write(taken.client);
        if client.is_some() {
            self.out.push(Output::NewClient(taken.account));
        }
        // Before the new notes are there: an update cannot settle what it makes a note of itself.
        let notes_settled = self.notes.settle(taken.client, taken.new_text);
        let due = self.now + self.settings.policy.rescue;
        for text in &notes {
            self.notes.add(text.clone(), Some(taken.account), due);
        }
        let along = Along {
            client,
            notes_settled,
            notes_made: notes,
            ticket: None,
        };
        let last = self.append(rows, along);
        if let Some(live) = self.peers.live_mut(taken.peer) {
            live.receipts.take(last);
        }
    }

    /// Puts back what no editor has put back in time.
    pub(super) fn put_back_due(&mut self) {
        let Some(document) = self.document() else {
            return;
        };
        let server = document.client();
        let due = self.notes.take_due(self.now);
        if due.is_empty() {
            return;
        }
        let texts: Vec<_> = due.iter().map(|note| note.text.clone()).collect();
        let Some(made) = self.document().map(|document| document.put_back(&texts)) else {
            return;
        };
        match made {
            Ok(updates) => self.store_put_back(&due, updates, server),
            Err(failure) => {
                self.notes
                    .postpone(due, self.now, self.settings.policy.rescue);
                match failure {
                    EditFailure::Refused { is_dirty: true, .. } => self.reload(ReloadReason::Undo),
                    EditFailure::Refused {
                        is_dirty: false, ..
                    } => {}
                    EditFailure::Fault(fault) => self.reload(ReloadReason::Fault(fault)),
                }
            }
        }
    }

    fn store_put_back(&mut self, due: &[Note], updates: Vec<OriginalUpdate>, server: ClientId) {
        for note in due {
            if let Some(account) = note.deleted_by {
                let bytes = note.text.text.len();
                self.out.push(Output::PutBack { account, bytes });
            }
        }
        let origin = Origin {
            writer: server,
            peer: None,
        };
        let row = |update| NewRow {
            update,
            author: None,
            origin,
        };
        let along = Along {
            notes_settled: due.iter().map(|note| NoteKey::from(&note.text)).collect(),
            ..Along::default()
        };
        self.append(updates.into_iter().map(row).collect(), along);
    }
}
