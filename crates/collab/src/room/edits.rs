//! Changes that the server makes itself, for the API.

use std::sync::Arc;

use zettel_api::UserId;
use zettel_doc::engine::{DocEngine, EditError, EditRefusal, TextRange};
use zettel_doc::markdown::Names;
use zettel_doc::words::QuoteError;

use super::io::{Allowance, EditRefused, Output, Plan, ReloadReason, Signed};
use super::log::{Along, NewRow};
use super::{Body, Room};
use crate::batch::{EditMakes, EditTicket, Origin, Receipt};
use crate::document::{Document, EditFailure};
use crate::position::LogSeq;

/// Why the words that somebody has quoted are not found on an open page.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum QuoteRefused {
    #[error(transparent)]
    Quote(#[from] QuoteError),
    /// The page cannot be asked, whatever is quoted.
    #[error(transparent)]
    Page(#[from] EditRefused),
}

impl<E: DocEngine> Room<E> {
    /// The text between two places that [`Plan::mark`] would put the mark of a comment thread on, piece by
    /// piece, as the document is at this moment, with what nobody has stored yet. It changes nothing.
    ///
    /// # Errors
    ///
    /// The engine's [`EditRefusal`] for a place that the page does not have, for a range without text that
    /// takes a mark and for more text than one thread may be about. [`EditRefused::Busy`] while the document
    /// is read again, and [`EditRefused::Ended`] once the room is over. A fault of the engine has the document
    /// read again, as for an edit: what the room answers says so ([`Output::Reload`]).
    pub fn words_between(
        &mut self,
        range: &TextRange,
    ) -> (Result<Vec<String>, EditRefused>, Vec<Output>) {
        let words = self.ask(|document| document.words_between(range));
        (words, std::mem::take(&mut self.out))
    }

    /// The range whose text says `quote`, as [`quoted`](zettel_doc::words::quoted()) finds it in the document as it
    /// is at this moment, for [`Plan::mark`]. It changes nothing. `names` are those that whoever asks can see.
    ///
    /// # Errors
    ///
    /// Why the words are not one place of the page, or as for [`words_between`](Self::words_between).
    pub fn range_of(
        &mut self,
        quote: &str,
        names: &Names,
    ) -> (Result<TextRange, QuoteRefused>, Vec<Output>) {
        let range = match self.ask(|document| document.range_of(quote, names)) {
            Ok(range) => range.map_err(QuoteRefused::from),
            Err(why) => Err(why.into()),
        };
        (range, std::mem::take(&mut self.out))
    }

    fn ask<T>(
        &mut self,
        question: impl FnOnce(&Document<E>) -> Result<T, EditError>,
    ) -> Result<T, EditRefused> {
        let document = match &self.body {
            Body::Open(document) => document,
            Body::Reloading(_) => return Err(EditRefused::Busy),
            Body::Over(why) => return Err(EditRefused::Ended(*why)),
        };
        match question(document) {
            Ok(answer) => Ok(answer),
            Err(EditError::Refused(why)) => Err(EditRefused::Refused(why)),
            Err(EditError::Fault(fault)) => {
                self.reload(ReloadReason::Fault(fault));
                Err(EditRefused::Busy)
            }
        }
    }

    /// Makes all edits of the plan. Nobody hears of any before all are stored in one transaction, so
    /// if one is refused, the document is loaded again and the change has never happened.
    pub(super) fn edit(&mut self, plan: Plan, author: UserId, ticket: EditTicket) {
        let is_full = !self.has_room_for(author, plan.bytes);
        let has_numbers = self.log.head() < LogSeq::LAST_FOR_EDITS;
        // In its own name an account writes what it may write. Here the server writes for somebody who may not.
        let is_paused = plan.signed == Signed::ByTheServer && self.only_reads(author);
        if is_full || is_paused || !has_numbers || !self.starting_over.is_open() {
            return self.answer(ticket, Err(EditRefused::Busy));
        }
        // Whatever waits in the slot is in the document, and nobody has seen it.
        let at = self.log.is_all_stored().then(|| self.log.stored_point());
        let Some(document) = self.document() else {
            return;
        };
        let writer = document.client();
        let Plan {
            make,
            receipt,
            signed,
            brings,
            bytes: _,
        } = plan;
        match document.edit(|tree| make(tree, at)) {
            Ok(updates) if updates.is_empty() => self.edited_nothing(ticket, author, receipt),
            Ok(updates) => {
                let origin = Origin { writer, peer: None };
                let (author_of_rows, through) = match signed {
                    Signed::ByWhoAsked => {
                        let through = receipt.as_ref().and_then(|receipt| receipt.through);
                        (Some(author), through)
                    }
                    Signed::ByTheServer => (None, None),
                };
                let row = |update| NewRow {
                    update,
                    author: author_of_rows,
                    through,
                    brings,
                    origin,
                };
                let along = Along {
                    ticket: Some(ticket),
                    receipt,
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

    /// Whether the account has caused so many faults that it writes nothing for now.
    fn only_reads(&self, account: UserId) -> bool {
        let allowance = self.allowances.get(&account).copied();
        match allowance.unwrap_or(Allowance::Everything) {
            Allowance::Reading => true,
            Allowance::Everything | Allowance::KnownClients | Allowance::Full => false,
        }
    }

    /// The page was as asked already. That is certain once it is stored. A receipt has to be stored then as well: the
    /// same request can come again, and by then the page may be another one.
    fn edited_nothing(
        &mut self,
        ticket: EditTicket,
        author: UserId,
        receipt: Option<Arc<Receipt>>,
    ) {
        // A mark that is on nothing is no mark, and nothing may be stored as if it were one.
        let makes = receipt.as_ref().and_then(|receipt| receipt.makes);
        if matches!(makes, Some(EditMakes::Mark(_))) {
            let nothing = EditRefused::Refused(EditRefusal::EmptyRange);
            return self.answer(ticket, Err(nothing));
        }
        if receipt
            .as_ref()
            .is_some_and(|receipt| receipt.is_to_store())
        {
            let along = Along {
                ticket: Some(ticket),
                receipt,
                account: Some(author),
                ..Along::default()
            };
            self.log.append(Vec::new(), along, self.now);
            return;
        }
        let head = self.log.head();
        self.unchanged_edits.push(ticket, head, author);
        self.answer_unchanged();
    }

    pub(super) fn answer_unchanged(&mut self) {
        let stored = self.log.stored();
        while let Some((ticket, needs)) = self.unchanged_edits.pop(stored) {
            self.answer(ticket, Ok(self.log.point(needs)));
        }
    }
}
