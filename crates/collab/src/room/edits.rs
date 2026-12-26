//! Changes that the server makes itself, for the API.

use zettel_api::UserId;
use zettel_doc::engine::DocEngine;

use super::Room;
use super::io::{EditRefused, Plan, ReloadReason};
use super::log::{Along, NewRow};
use crate::document::EditFailure;
use crate::position::LogSeq;
use crate::slot::{EditTicket, Origin};

impl<E: DocEngine> Room<E> {
    /// Makes all edits of the plan. Nobody hears of any before all are stored in one transaction, so
    /// if one is refused, the document is loaded again and the change has never happened.
    pub(super) fn edit(&mut self, plan: Plan, author: UserId, ticket: EditTicket) {
        let unsaved = self.log.slot().unsaved_of(author);
        let is_full = unsaved.bytes >= self.settings.policy.share_bytes;
        let has_numbers = self.log.head() < LogSeq::LAST_FOR_EDITS;
        if is_full || !has_numbers || !self.starting_over.is_open() {
            return self.answer(ticket, Err(EditRefused::Busy));
        }
        // Whatever waits in the slot is in the document, and nobody has seen it.
        let at = self.log.is_all_stored().then(|| self.log.stored_point());
        let Some(document) = self.document() else {
            return;
        };
        let writer = document.client();
        match document.edit(|tree| (plan.0)(tree, at)) {
            Ok(updates) if updates.is_empty() => self.edited_nothing(ticket),
            Ok(updates) => {
                let origin = Origin { writer, peer: None };
                let row = |update| NewRow {
                    update,
                    author: Some(author),
                    origin,
                };
                let along = Along {
                    ticket: Some(ticket),
                    account: Some(author),
                    ..Along::default()
                };
                self.append(updates.into_iter().map(row).collect(), along);
            }
            Err(EditFailure::Refused { why, is_dirty }) => {
                self.answer(ticket, Err(why));
                if is_dirty {
                    self.reload(ReloadReason::Undo);
                }
            }
            Err(EditFailure::Fault(fault)) => {
                self.answer(ticket, Err(EditRefused::Busy));
                self.reload(ReloadReason::Fault(fault));
            }
        }
    }

    /// The page was as asked already. That is certain once it is stored.
    fn edited_nothing(&mut self, ticket: EditTicket) {
        let head = self.log.head();
        self.unchanged_edits.push((ticket, head));
        self.answer_unchanged();
    }

    pub(super) fn answer_unchanged(&mut self) {
        let stored = self.log.stored();
        let done = self
            .unchanged_edits
            .extract_if(.., |(_, head)| stored.covers(*head));
        for (ticket, head) in done.collect::<Vec<_>>() {
            self.answer(ticket, Ok(self.log.point(head)));
        }
    }
}
