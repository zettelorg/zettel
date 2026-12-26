//! Text that somebody deletes without having seen it. It is not lost: the editor of whoever wrote it
//! puts it back, or the room does.

use zettel_api::{EditRefusal, UserId};
use zettel_doc::engine::{ClientId, DocEngine, Erased, UnseenText};

use super::io::{Output, ReloadReason};
use super::log::{Along, NewRow};
use super::notes::{GAP, OpenNote};
use super::{Body, Room};
use crate::document::EditFailure;
use crate::frames::Rescue;
use crate::put_back::Placed;
use crate::slot::{Note, NoteChange, NoteKey, Origin, PeerId};
use crate::update::OriginalUpdate;

/// An update that is in the document and not in the save slot yet.
#[derive(Debug)]
pub(super) struct Taken {
    pub(super) peer: PeerId,
    pub(super) client: ClientId,
    pub(super) account: UserId,
    pub(super) update: OriginalUpdate,
    pub(super) cleanup: Option<OriginalUpdate>,
    /// What it brings that was not there. Asked for only when a note could need it.
    pub(super) new_text: String,
    /// What the browser says that it puts back.
    pub(super) rescue: Option<Rescue>,
}

/// What follows from an update that was taken, and is stored together with it.
#[derive(Default)]
struct Consequences {
    /// Edits by the server.
    edits: Vec<OriginalUpdate>,
    /// What of them has put text back.
    put_back: Vec<Placed>,
    put_back_bytes: usize,
    /// Text that the editor of its author is to put back.
    notes: Vec<Note>,
}

fn bytes_of(updates: &[OriginalUpdate]) -> usize {
    updates.iter().map(|update| update.as_bytes().len()).sum()
}

impl<E: DocEngine> Room<E> {
    /// The update has deleted by name what was dead already. If that text waits to be put back, or has
    /// been, its author does not want it any more.
    pub(super) fn has_consequences(&self, erased: &Erased) -> bool {
        !erased.is_empty()
            && (self.notes.is_touched_by(erased) || !self.put_backs.corrections(erased).is_empty())
    }

    /// Finishes an update that was applied: nothing that nobody decided to delete stays deleted, and
    /// nothing that somebody did comes back.
    pub(super) fn follow_up(&mut self, taken: Taken, unseen: Vec<UnseenText>, erased: &Erased) {
        // Text of its own that came for a block that is gone. It is on nobody's page, so it answers no
        // note.
        let mut taken = taken;
        for dead in unseen.iter().filter(|text| text.client == taken.client) {
            taken.new_text = taken.new_text.replacen(&dead.text, GAP, 1);
        }
        let (theirs, ours): (Vec<_>, Vec<_>) = unseen
            .into_iter()
            .map(Note::from)
            .partition(|note| self.can_rescue(note.key.client));
        match self.edit_after(&ours, erased) {
            Ok(consequences) => {
                self.put_backs.erase(erased);
                let notes = self.notes.erase(erased);
                let consequences = Consequences {
                    notes: theirs,
                    ..consequences
                };
                self.store(taken, consequences, notes);
            }
            // Without room for the text, it must not be deleted. The document has the update, so it is
            // loaded again without it.
            Err(EditFailure::Refused { .. }) => {
                self.refuse(taken.peer, EditRefusal::DocumentFull);
                self.reload(ReloadReason::Undo);
            }
            Err(EditFailure::Fault(fault)) => self.broken_by(taken.peer, taken.account, fault),
        }
    }

    /// The server's own edits. If they fail, nothing in the room has changed but the document.
    fn edit_after(&mut self, ours: &[Note], erased: &Erased) -> Result<Consequences, EditFailure> {
        let corrections = self.put_backs.corrections(erased);
        let Some(document) = self.document() else {
            return Ok(Consequences::default());
        };
        let mut edits = document.correct(&corrections)?;
        let (inserted, put_back) = document.put_back(ours)?;
        let put_back_bytes = bytes_of(&inserted);
        edits.extend(inserted);
        Ok(Consequences {
            edits,
            put_back,
            put_back_bytes,
            notes: Vec::new(),
        })
    }

    /// Leaves an update for the next save, together with everything that follows from it. `changes` is
    /// what has already happened to notes.
    fn store(&mut self, taken: Taken, after: Consequences, mut changes: Vec<NoteChange>) {
        let Some(server) = self.document().map(|document| document.client()) else {
            return;
        };
        let bytes = after.put_back_bytes;
        if bytes > 0 {
            let account = taken.account;
            self.out.push(Output::PutBack { account, bytes });
        }
        let most_bytes = self.settings.policy.put_back_bytes;
        self.put_backs.add(after.put_back, most_bytes);
        let due = self.now + self.settings.policy.rescue;
        for note in after.notes {
            changes.push(NoteChange::Keep(note.clone()));
            self.notes.add(note, Some(taken.account), due);
        }
        // Also the new ones: after a reconnect, one update can bring a text and put it back.
        let answered = self.answered_by(&taken);
        self.notes.forget(&answered);
        changes.extend(answered.into_iter().map(NoteChange::Forget));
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
        let original_bytes = original.update.as_bytes().len();
        let mut rows = vec![original];
        rows.extend(taken.cleanup.map(|update| by_engine(update, taken.client)));
        rows.extend(
            after
                .edits
                .into_iter()
                .map(|update| by_engine(update, server)),
        );

        let client = self.claims.write(taken.client);
        if client.is_some() {
            self.out.push(Output::NewClient(taken.account));
        }
        let along = Along {
            client,
            notes: changes,
            ticket: None,
        };
        let last = self.append(rows, along);
        if let Some(live) = self.peers.live_mut(taken.peer) {
            live.receipts.take(last);
            live.receipts.make_up(original_bytes);
        }
    }

    /// Which open notes the text of this update answers.
    fn answered_by(&self, taken: &Taken) -> Vec<NoteKey> {
        let Body::Open(document) = &self.body else {
            return Vec::new();
        };
        let (added, rescue) = (taken.new_text.clone(), taken.rescue.as_ref());
        let is_in_place = |note: &Note| document.has_in_place(note);
        self.notes
            .answered(taken.client, added, rescue, is_in_place)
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
        let notes: Vec<_> = due.iter().map(|open| open.note.clone()).collect();
        let Some(made) = self.document().map(|document| document.put_back(&notes)) else {
            return;
        };
        match made {
            Ok((updates, placed)) => {
                let most_bytes = self.settings.policy.put_back_bytes;
                self.put_backs.add(placed, most_bytes);
                self.store_put_back(&due, updates, server);
            }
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

    fn store_put_back(&mut self, due: &[OpenNote], updates: Vec<OriginalUpdate>, server: ClientId) {
        for open in due {
            if let Some(account) = open.deleted_by {
                let bytes = open.note.text.text.len();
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
            notes: due
                .iter()
                .map(|open| NoteChange::Forget(open.note.key))
                .collect(),
            ..Along::default()
        };
        self.append(updates.into_iter().map(row).collect(), along);
    }
}
