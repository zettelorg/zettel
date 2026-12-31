//! Text that somebody deletes without having seen it. It is not lost: the editor of whoever wrote it
//! puts it back, or the room does.

use std::collections::BTreeSet;

use zettel_api::{EditRefusal, UserId};
use zettel_doc::engine::{AddedText, ClientId, DocEngine, Erased, UnseenText};

use super::Room;
use super::io::{Output, ReloadReason};
use super::log::{Along, NewRow};
use super::notes::{Cause, OpenNote};
use crate::batch::{Brings, Origin, PeerId};
use crate::document::EditFailure;
use crate::frames::Rescue;
use crate::note::{Note, NoteStep};
use crate::put_back::Placed;
use crate::rescued::arrived;
use crate::update::OriginalUpdate;

/// An update that is in the document and not in the save slot yet.
#[derive(Debug)]
pub(super) struct Taken {
    pub(super) peer: PeerId,
    pub(super) client: ClientId,
    pub(super) account: UserId,
    pub(super) update: OriginalUpdate,
    pub(super) cleanup: Option<OriginalUpdate>,
    /// The letters that it brings and that were not there. Asked for only when it says that it puts
    /// something back.
    pub(super) added: Vec<AddedText>,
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
    /// Text that the editor of its author is to put back.
    lost: Vec<UnseenText>,
}

impl<E: DocEngine> Room<E> {
    /// The update has deleted by name what was dead already. If that text waits to be put back, or has
    /// been, its author does not want it any more.
    pub(super) fn has_consequences(&self, erased: &Erased) -> bool {
        !erased.is_empty()
            && (self.notes.is_touched_by(erased) || !self.put_backs.withdrawals(erased).is_empty())
    }

    /// Finishes an update that was applied: nothing that nobody decided to delete stays deleted, and
    /// nothing that somebody did comes back.
    pub(super) fn follow_up(&mut self, taken: Taken, unseen: Vec<UnseenText>, erased: &Erased) {
        // Few bytes can delete much. What is put back costs time and room, so there is an end to it for
        // everybody, and then nothing is deleted.
        let bytes = unseen.iter().map(UnseenText::bytes).sum();
        if !unseen.is_empty() && !self.has_room_for_notes(taken.account, unseen.len(), bytes) {
            // Whoever has only typed where somebody else has deleted has done nothing wrong.
            if unseen.iter().any(|text| text.client != taken.client) {
                self.out.push(Output::Strike(taken.account));
            }
            return self.undo(&taken);
        }
        let (theirs, ours): (Vec<_>, Vec<_>) = unseen
            .into_iter()
            .partition(|text| self.can_rescue(text.client));
        if !ours.is_empty() {
            // The page has to be read to find the places.
            self.charge(taken.account, self.document_bytes);
        }
        match self.edit_after(ours, erased) {
            Ok(consequences) => {
                self.put_backs.erase(erased);
                let changed = self.notes.erase(erased);
                self.charge(taken.account, changed.rewritten);
                let consequences = Consequences {
                    lost: theirs,
                    ..consequences
                };
                self.store(taken, consequences, changed.steps);
            }
            // Without room for the text, it must not be deleted.
            Err(EditFailure::Refused { .. }) => self.undo(&taken),
            Err(EditFailure::Fault(fault)) => self.broken_by(taken.peer, taken.account, fault),
        }
    }

    /// The document has an update that it may not have, so it is loaded again without it.
    fn undo(&mut self, taken: &Taken) {
        self.charge(taken.account, self.document_bytes);
        self.refuse(taken.peer, EditRefusal::DocumentFull);
        self.reload(ReloadReason::Undo);
    }

    /// The server's own edits. If they fail, nothing in the room has changed but the document.
    fn edit_after(
        &mut self,
        ours: Vec<UnseenText>,
        erased: &Erased,
    ) -> Result<Consequences, EditFailure> {
        let withdrawals = self.put_backs.withdrawals(erased);
        let Some(document) = self.document() else {
            return Ok(Consequences::default());
        };
        let mut edits = document
            .withdraw(&withdrawals)
            .map_err(EditFailure::Fault)?;
        let ours = ours.into_iter().map(Note::from).collect();
        let (updates, put_back) = document.put_back(ours)?;
        edits.extend(updates);
        Ok(Consequences {
            edits,
            put_back,
            lost: Vec::new(),
        })
    }

    /// Leaves an update for the next save, together with everything that follows from it. `changes` is
    /// what has already happened to notes.
    fn store(&mut self, taken: Taken, after: Consequences, mut steps: Vec<NoteStep>) {
        let Some(server) = self.document().map(|document| document.client()) else {
            return;
        };
        let put_back = after.put_back.iter();
        let bytes = put_back
            .map(|placed| placed.text.original().text.len())
            .sum();
        if bytes > 0 {
            let account = taken.account;
            self.out.push(Output::PutBack { account, bytes });
        }
        let most_bytes = self.settings.policy.put_back_bytes;
        self.put_backs.add(after.put_back, most_bytes);
        for text in after.lost {
            let cause = if text.client == taken.client {
                Cause::LateText(taken.account)
            } else {
                Cause::Deletion(taken.account)
            };
            steps.push(self.notes.add(text, Some(cause)));
        }
        // Also of the new ones: one update can bring a text for a block that is gone, and its copy.
        steps.extend(self.settle_notes(&taken));
        let by_engine = |update, writer| NewRow {
            update,
            author: None,
            through: None,
            brings: Brings::New,
            origin: Origin { writer, peer: None },
        };
        let original = NewRow {
            update: taken.update,
            author: Some(taken.account),
            through: None,
            brings: Brings::New,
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
            notes: steps,
            ticket: None,
            receipt: None,
            account: Some(taken.account),
        };
        let last = self.append(rows, along);
        if let Some(live) = self.peers.live_mut(taken.peer) {
            live.receipts.take(last);
            live.receipts.make_up(original_bytes);
        }
    }

    /// Settles what this update has put back, see [`rescued`](crate::rescued). Without a word of its
    /// browser it settles nothing: what looks like the text can be anything.
    fn settle_notes(&mut self, taken: &Taken) -> Vec<NoteStep> {
        // An update that only repeats what is known adds no letters, whatever its browser says.
        let Some(rescue) = taken.rescue.as_ref().filter(|_| !taken.added.is_empty()) else {
            return Vec::new();
        };
        let named = rescue.sorted();
        let texts = self.notes.of(taken.client);
        let texts: Vec<_> = texts
            .filter(|text| !text.among(&named).is_empty())
            .collect();
        let (clocks, compared) = arrived(rescue, &taken.added, &texts);
        let read: usize = texts.iter().map(|text| text.bytes()).sum();
        let changed = self.notes.settle(taken.client, &clocks);
        self.charge(taken.account, read + compared + changed.rewritten);
        changed.steps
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
        let causes = due.iter().filter_map(|open| Some(open.cause?.account()));
        // The page is read once for all of them.
        for account in causes.collect::<BTreeSet<_>>() {
            self.charge(account, self.document_bytes);
        }
        let note = |open: &OpenNote| Note {
            key: open.key,
            text: open.text.text(),
        };
        let notes = due.iter().map(note).collect();
        let Some(made) = self.document().map(|document| document.put_back(notes)) else {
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
            if let Some(Cause::Deletion(account)) = open.cause {
                let bytes = open.text.original().text.len();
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
            through: None,
            brings: Brings::New,
            origin,
        };
        let along = Along {
            account: None,
            notes: due.iter().map(|open| NoteStep::Gone(open.key)).collect(),
            ..Along::default()
        };
        self.append(updates.into_iter().map(row).collect(), along);
    }
}
