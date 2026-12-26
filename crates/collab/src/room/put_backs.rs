//! What the room has put back, in case that its author had deleted it and nobody knew yet.

use std::collections::VecDeque;

use zettel_doc::engine::{Erased, Remains};

use crate::put_back::{Placed, Withdrawal};

/// The newest of them, for as long as the room is open. Without one of them a text stays on the page
/// that its author has deleted, and is deleted once more.
#[derive(Debug, Default)]
pub(crate) struct PutBacks {
    placed: VecDeque<Placed>,
    bytes: usize,
}

impl PutBacks {
    pub(crate) fn add(&mut self, placed: Vec<Placed>, most_bytes: usize) {
        self.placed.extend(placed);
        self.count();
        while self.bytes > most_bytes {
            let oldest = self.placed.pop_front();
            self.bytes -= oldest.map_or(self.bytes, |placed| placed.bytes());
        }
    }

    fn count(&mut self) {
        self.bytes = self.placed.iter().map(Placed::bytes).sum();
    }

    /// The memory that they take.
    pub(crate) fn held(&self) -> usize {
        self.bytes + self.placed.capacity() * size_of::<Placed>()
    }

    /// The letters on the page that have to go. These are the very ones that the server wrote, whatever
    /// became of the blocks. So it costs nothing to find them, however large the page is.
    pub(crate) fn withdrawals(&self, erased: &Erased) -> Vec<Withdrawal> {
        let touched = self.placed.iter();
        let touched = touched.filter(|placed| erased.touches(placed.text.original()));
        touched
            .filter_map(|placed| placed.withdrawal(erased))
            .collect()
    }

    /// The texts, as they were when they were lost.
    pub(crate) fn texts(&self) -> impl Iterator<Item = &Remains> {
        self.placed.iter().map(|placed| &placed.text)
    }

    /// They have gone.
    pub(crate) fn erase(&mut self, erased: &Erased) {
        self.placed.retain_mut(|placed| {
            let clocks = erased.clocks(placed.text.original().client);
            placed.text.take_out(clocks);
            !placed.text.is_empty()
        });
        self.count();
    }
}
