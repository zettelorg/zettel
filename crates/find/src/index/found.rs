//! What a search has found so far.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use super::FoundBy;
use super::lexicon::Slot;
use crate::best::best;
use crate::score::Score;
use crate::terms::Terms;

#[derive(Debug, Default)]
pub(super) struct Found {
    hits: Vec<Hit>,
    /// The place of each row in `hits`.
    rows: BTreeMap<Slot, usize>,
    /// What the rows were found with, a step after the other.
    terms: Vec<Terms>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct Hit {
    pub(super) place: Ranked,
    pub(super) by: FoundBy,
    /// The place of its terms in [`Found::terms`].
    terms: usize,
}

/// A row by its place in the result: the better comes first, and of equal ones the lower number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Ranked {
    pub(super) score: Reverse<Score>,
    pub(super) number: u32,
    pub(super) slot: Slot,
}

impl Found {
    /// Takes the terms of the next hits.
    pub(super) fn with(&mut self, terms: Terms) {
        self.terms.push(terms);
    }

    pub(super) fn len(&self) -> usize {
        self.hits.len()
    }

    pub(super) fn has(&self, row: Slot) -> bool {
        self.rows.contains_key(&row)
    }

    /// Adds a row, or if it is there already keeps the better of the two.
    pub(super) fn add(&mut self, place: Ranked, by: FoundBy) {
        let hit = Hit {
            place,
            by,
            terms: self.terms.len().saturating_sub(1),
        };
        let at = self.rows.get(&place.slot);
        if let Some(before) = at.and_then(|at| self.hits.get_mut(*at)) {
            if hit.place < before.place {
                *before = hit;
            }
            return;
        }
        self.rows.insert(place.slot, self.hits.len());
        self.hits.push(hit);
    }

    /// The best `most` rows in order, each with the terms it was found with.
    pub(super) fn best(self, most: usize) -> impl Iterator<Item = (Hit, Terms)> {
        let terms = self.terms;
        let hits = best(self.hits, most, |hit| hit.place);
        hits.filter_map(move |hit| Some((hit, terms.get(hit.terms)?.clone())))
    }
}
