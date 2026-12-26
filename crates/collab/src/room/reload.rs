//! Reading the document again after something went wrong with it.
//!
//! The engine cannot undo. So after a fault, or after a change that was made only in part, the
//! document is dropped and loaded from what is stored and what waits in the save slot. Nobody
//! notices more than a pause.

use std::collections::HashSet;

use zettel_doc::engine::{ClientId, DocEngine};

use super::io::{EditRefused, OpenBody, Output, ReloadReason};
use super::notes::Notes;
use super::{Body, Room, settling};
use crate::close::CloseReason;
use crate::document::Document;
use crate::position::LogSeq;
use crate::slot::{Note, NoteChange};

/// What the page that is loaded can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Trust {
    /// The room knows what is stored, and needs only the content.
    Room,
    /// The database knows, and what waits gets new numbers.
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
            ReloadReason::Conflict | ReloadReason::LeftOut(_) => Trust::Database,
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
        for (ticket, _) in std::mem::take(&mut self.unchanged_edits) {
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
        for row in self.log.slot().rows() {
            if document.apply(&row.update, row.origin.writer).is_err() {
                return self.leave_out(row.seq);
            }
        }
        self.document_bytes = body.content.bytes() + self.log.slot().unsaved().bytes;
        self.body = Body::Open(document);
        self.log.slot().hold(false);
    }

    /// An update that is left out has answered no note, and has made none.
    fn reload_notes(&mut self, stored: &[Note]) {
        let due = self.now + self.settings.policy.rescue;
        self.notes = Notes::loaded(stored, due);
        for change in self.log.slot().note_changes() {
            self.notes.forget(&HashSet::from([change.key()]));
            if let NoteChange::Keep(note) = change {
                self.notes.add(note, None);
            }
        }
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
