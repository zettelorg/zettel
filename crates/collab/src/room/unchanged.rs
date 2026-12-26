//! Changes by the server that changed nothing.

use std::collections::{BTreeMap, VecDeque};

use zettel_api::UserId;

use super::log::Stored;
use crate::batch::{EditTicket, Unsaved};
use crate::position::LogSeq;

/// The page was as asked already. That is certain once it is stored, so whoever asked waits until then.
#[derive(Debug, Default)]
pub(crate) struct Unchanged {
    /// With the entry that each waits for. These never go down.
    edits: VecDeque<(EditTicket, LogSeq, UserId)>,
    by_author: BTreeMap<UserId, usize>,
}

impl Unchanged {
    /// Somebody waits for each, so it counts like an entry.
    const PER_EDIT: usize = Unsaved::PER_ROW;

    pub(crate) fn push(&mut self, ticket: EditTicket, needs: LogSeq, author: UserId) {
        self.edits.push_back((ticket, needs, author));
        *self.by_author.entry(author).or_default() += 1;
    }

    /// The next one that is certain now.
    pub(crate) fn pop(&mut self, stored: Stored) -> Option<(EditTicket, LogSeq)> {
        let next = self
            .edits
            .pop_front_if(|(_, needs, _)| stored.covers(*needs));
        let (ticket, needs, author) = next?;
        if self.edits.is_empty() {
            // The list would keep its room.
            self.edits = VecDeque::new();
        }
        if let Some(count) = self.by_author.get_mut(&author) {
            *count -= 1;
            if *count == 0 {
                self.by_author.remove(&author);
            }
        }
        Some((ticket, needs))
    }

    /// Nobody can say any more whether these are true.
    pub(crate) fn take_all(&mut self) -> impl Iterator<Item = EditTicket> + use<> {
        let edits = std::mem::take(self).edits.into_iter();
        edits.map(|(ticket, ..)| ticket)
    }

    pub(crate) fn held_for(&self, author: UserId) -> usize {
        self.by_author
            .get(&author)
            .map_or(0, |count| count * Self::PER_EDIT)
    }

    /// The memory that all of them take.
    pub(crate) fn held(&self) -> usize {
        self.edits.capacity() * size_of::<(EditTicket, LogSeq, UserId)>()
            + self.by_author.len() * 2 * size_of::<(UserId, usize)>()
    }
}
