//! What the room has put back, in case that its author had deleted it and nobody knew yet.

use std::collections::VecDeque;

use zettel_doc::engine::Erased;

use crate::put_back::{Correction, Placed};

/// The newest of them, for as long as the room is open. Without one of them a text stays on the page
/// that its author has deleted, and is deleted once more.
#[derive(Debug, Default)]
pub(crate) struct PutBacks(VecDeque<Placed>);

impl PutBacks {
    pub(crate) fn add(&mut self, placed: Vec<Placed>, most_bytes: usize) {
        self.0.extend(placed);
        let mut bytes: usize = self.0.iter().map(|placed| placed.text.text.len()).sum();
        while bytes > most_bytes {
            let oldest = self.0.pop_front();
            bytes -= oldest.map_or(bytes, |placed| placed.text.text.len());
        }
    }

    pub(crate) fn is_touched_by(&self, erased: &Erased) -> bool {
        self.0.iter().any(|placed| erased.touches(&placed.text))
    }

    /// What has to change on the page.
    pub(crate) fn corrections(&self, erased: &Erased) -> Vec<Correction> {
        let touched = self.0.iter().filter(|placed| erased.touches(&placed.text));
        let correction = |placed: &Placed| {
            let mut text = placed.text.clone();
            text.erase(erased);
            Correction {
                block: placed.block.clone(),
                old: placed.text.text.clone(),
                new: text.text,
            }
        };
        touched.map(correction).collect()
    }

    /// The page has been changed like that.
    pub(crate) fn erase(&mut self, erased: &Erased) {
        self.0.retain_mut(|placed| {
            placed.text.erase(erased);
            !placed.text.text.is_empty()
        });
    }
}
