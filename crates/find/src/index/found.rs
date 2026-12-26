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
    ///
    /// Rows with the same score are equal as far as their own titles go. Between those, and only
    /// between those, `above` decides: it is asked, with the step that found the row, how much the
    /// pages above it have of what was typed, and the row with more comes first. It is asked about
    /// nothing when no two of the best are equal.
    pub(super) fn best(
        self,
        most: usize,
        mut above: impl FnMut(Slot, usize, &Terms) -> u32,
    ) -> impl Iterator<Item = (Hit, Terms)> {
        let terms = self.terms;
        let first: Vec<Hit> = best(self.hits.clone(), most, |hit| hit.place).collect();
        let chosen = match first.last().map(|hit| hit.place.score) {
            Some(last) if has_equals(&first, &self.hits, last) => {
                // Everything that is not worse than the last of the best could take its place.
                let level = self.hits.into_iter().filter(|hit| hit.place.score <= last);
                let weighed = level.map(|hit| {
                    let terms = terms.get(hit.terms);
                    let has = terms.map_or(0, |terms| above(hit.place.slot, hit.terms, terms));
                    (hit, has)
                });
                let key = |(hit, has): &(Hit, u32)| (hit.place.score, Reverse(*has), hit.place);
                best(weighed.collect(), most, key)
                    .map(|(hit, _)| hit)
                    .collect()
            }
            Some(_) | None => first,
        };
        chosen
            .into_iter()
            .filter_map(move |hit| Some((hit, terms.get(hit.terms)?.clone())))
    }
}

/// Whether two of the best have the same score, or one of them has the score of a row that was left
/// out: only then is there anything to decide.
fn has_equals(first: &[Hit], all: &[Hit], last: Reverse<Score>) -> bool {
    let among = first.iter().zip(first.iter().skip(1));
    let scored = |hits: &[Hit]| hits.iter().filter(|hit| hit.place.score == last).count();
    among
        .into_iter()
        .any(|(one, next)| one.place.score == next.place.score)
        || scored(all) > scored(first)
}
