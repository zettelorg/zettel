//! Reading the document again after something went wrong with it.
//!
//! The engine cannot undo. So after a fault, or after a change that was made only in part, the
//! document is dropped and loaded from what is stored and what waits in the save slot. Nobody
//! notices more than a pause.

use zettel_doc::engine::{Applied, ClientId, DocEngine, Remains};

use super::io::{EditRefused, OpenBody, Output, ReloadReason};
use super::notes::Notes;
use super::{Body, Room, settling};
use crate::close::CloseReason;
use crate::document::Document;
use crate::note::Note;
use crate::position::LogSeq;

/// What the page that is loaded can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trust {
    /// The room knows what is stored, and needs only the content.
    Room,
    /// The database knows, and what waits gets new numbers. There can be entries that nobody here has heard of.
    Database,
}

impl<E: DocEngine> Room<E> {
    pub(super) fn reload(&mut self, why: ReloadReason) {
        if matches!(self.body, Body::Over(_)) {
            return;
        }
        let trust = match why {
            ReloadReason::Fault(_)
            | ReloadReason::Undo
            | ReloadReason::Diverged
            | ReloadReason::Late => Trust::Room,
            ReloadReason::Conflict | ReloadReason::Passed | ReloadReason::LeftOut(_) => {
                Trust::Database
            }
        };
        self.awaits_batch = false;
        self.log.slot().hold(true);
        self.body = Body::Reloading(trust);
        self.out.push(Output::Reload(why));
    }

    /// Other entries have the numbers of the ones that were to be saved. Nobody has heard of those, so
    /// they get new numbers. What the sockets were sent no longer fits the log, so they join again.
    pub(super) fn renumber(&mut self, why: ReloadReason) {
        self.close_all(CloseReason::Restarting);
        for ticket in self.unchanged_edits.take_all() {
            self.answer(ticket, Err(EditRefused::Busy));
        }
        self.reload(why);
    }

    pub(super) fn reloaded(&mut self, body: &OpenBody, client: ClientId) {
        let Body::Reloading(trust) = self.body else {
            return;
        };
        let config = self.settings.document.clone();
        let mut document = match Document::load(&body.content, client, config) {
            Ok(document) => document,
            Err(error) => {
                self.out.push(Output::Unreadable(error));
                return self.end(CloseReason::Unreadable);
            }
        };
        if trust == Trust::Database {
            self.log.rebase(body.last);
            self.settling = settling(body, self.now, &self.settings.policy);
            self.reload_notes(&body.notes);
        }
        let mut known = (trust == Trust::Database).then(|| self.known_losses());
        for row in self.log.slot().rows() {
            match document.apply(&row.update, row.origin.writer) {
                Ok(applied) => {
                    if let Some(known) = &mut known {
                        self.note_losses(row.seq, applied, known);
                    }
                }
                Err(_) => return self.leave_out(row.seq),
            }
        }
        self.document_bytes = body.content.bytes() + self.log.slot().unsaved().bytes;
        self.body = Body::Open(document);
        self.log.slot().hold(false);
        self.separate_notes();
    }

    /// What waits must be complete first: the steps are saved with it, or alone.
    fn separate_notes(&mut self) {
        let steps = self.notes.separate();
        if !steps.is_empty() {
            self.log.add_notes(self.log.head(), steps, self.now);
        }
    }

    /// The texts that were found to be lost before, and are noted or back on the page.
    fn known_losses(&self) -> Vec<Remains> {
        let noted = self.log.slot().lost_texts().into_iter();
        noted.chain(self.put_backs.texts().cloned()).collect()
    }

    /// An update that waits has met entries that this room did not know of. Somebody may have deleted the block
    /// that it types in, or typed in the one that it deletes. Nobody has seen that, so the text is noted, and
    /// goes back in time like any other: by then its author may be here again.
    fn note_losses(&mut self, seq: LogSeq, applied: Applied, known: &mut Vec<Remains>) {
        let (unseen, erased) = match applied {
            Applied::Unchanged { erased } => (Vec::new(), erased),
            Applied::Changed {
                cleanup: _,
                unseen,
                erased,
            } => (unseen, erased),
        };
        let mut steps = self.notes.erase(&erased).steps;
        for text in unseen {
            let mut text = Remains::new(text);
            let client = text.original().client;
            for known in known.iter().map(Remains::original) {
                if known.client == client {
                    let mut clocks = known.clocks.clone();
                    clocks.sort_unstable_by_key(|range| range.start);
                    text.take_out(&clocks);
                }
            }
            if !text.is_empty() {
                known.push(text.clone());
                steps.push(self.notes.add(text.text(), None));
            }
        }
        if !steps.is_empty() {
            self.log.add_notes(seq, steps, self.now);
        }
    }

    /// An update that is left out has answered no note, and has made none.
    fn reload_notes(&mut self, stored: &[Note]) {
        let notes = self.log.slot().reload_notes(stored);
        let due = self.now + self.settings.policy.rescue;
        self.notes = Notes::loaded(notes, due);
    }

    /// An entry that is not known to be stored does not fit the document any more. It cannot be saved
    /// then, or the page could never be loaded again, and nobody was told that it is. Everything else
    /// stays.
    fn leave_out(&mut self, seq: LogSeq) {
        let Some(group) = self.log.slot().remove(seq) else {
            // It is in the batch that is out, which cannot be changed and may be stored already. When it
            // has ended, the page is loaded with it or has other entries there.
            self.awaits_batch = true;
            return;
        };
        if let Some(ticket) = group.ticket {
            self.answer(ticket, Err(EditRefused::Busy));
        }
        if let Some(row) = group.client {
            self.claims.unwrite(row.client);
        }
        self.renumber(ReloadReason::LeftOut(seq));
    }

    pub(super) fn batch_has_ended(&mut self) {
        if std::mem::take(&mut self.awaits_batch) {
            self.reload(ReloadReason::Late);
        }
    }
}
