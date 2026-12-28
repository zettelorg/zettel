//! In which order letters read that come for a text which is gone.
//!
//! The document does not say: it throws them away as they come. But each was typed next to another,
//! and the update names that one. One client wrote them, one after the other, so each goes exactly
//! there.

use std::collections::BTreeMap;
use std::ops::Range;

use super::clocks::Clocks;
use super::unseen::Characters;
use super::update::{Holds, Id, Place, Section, UpdateScan};

/// Clocks that follow each other and read in one go.
#[derive(Debug)]
struct Stretch {
    first: Id,
    len: u64,
    before: Option<usize>,
    after: Option<usize>,
}

/// What an update adds to texts: letters, marks, and what is deleted already. Each of these can be
/// next to another. Those that were typed next to each other are one row.
#[derive(Debug, Default)]
pub(super) struct Rows {
    stretches: Vec<Stretch>,
    /// Each stretch by its first clock.
    places: BTreeMap<Id, usize>,
}

impl Rows {
    /// `clocks` is what the document had before.
    pub(super) fn read(update: &UpdateScan<'_>, clocks: &Clocks) -> Self {
        let mut rows = Self::default();
        for (id, step) in update.sections.iter().flat_map(Section::steps) {
            let is_in_text = match step.holds {
                Holds::Text(_) | Holds::Mark | Holds::Nothing => true,
                Holds::Gap | Holds::Element | Holds::TextNode | Holds::Value(_) => false,
            };
            let end = id.clock + step.len;
            let clock = id.clock.max(clocks.of(id.client));
            if is_in_text && clock < end {
                // What goes on after something known is next to that, and it is not in here.
                let place = (clock == id.clock).then_some(step.place);
                rows.add(Id { clock, ..id }, end - clock, place);
            }
        }
        rows
    }

    fn add(&mut self, first: Id, len: u64, place: Option<Place>) {
        let (left, right) = match place {
            Some(Place::Beside { left, right }) => (left, right),
            Some(Place::In(_) | Place::Root | Place::Attribute(..) | Place::Nowhere) | None => {
                (None, None)
            }
        };
        let before = left.and_then(|left| self.that_ends_with(left));
        let after = match before {
            Some(before) => self.stretches.get(before).and_then(|found| found.after),
            None => right.and_then(|right| self.that_begins_with(right)),
        };
        // Nearly all typing goes on where it was.
        if let (Some(before), None) = (before, after)
            && let Some(stretch) = self.stretches.get_mut(before)
            && stretch.first.client == first.client
            && stretch.first.clock + stretch.len == first.clock
        {
            stretch.len += len;
            return;
        }
        let before = before.or_else(|| self.stretches.get(after?)?.before);
        self.insert(Stretch {
            first,
            len,
            before,
            after,
        });
    }

    fn insert(&mut self, stretch: Stretch) {
        let index = self.stretches.len();
        if let Some(before) = stretch.before.and_then(|at| self.stretches.get_mut(at)) {
            before.after = Some(index);
        }
        if let Some(after) = stretch.after.and_then(|at| self.stretches.get_mut(at)) {
            after.before = Some(index);
        }
        self.places.insert(stretch.first, index);
        self.stretches.push(stretch);
    }

    fn that_has(&self, id: Id) -> Option<usize> {
        let (_, index) = self.places.range(..=id).next_back()?;
        let stretch = self.stretches.get(*index)?;
        let is_in =
            stretch.first.client == id.client && id.clock < stretch.first.clock + stretch.len;
        is_in.then_some(*index)
    }

    /// The stretch that ends with this clock. If one goes on after it, that is cut there.
    fn that_ends_with(&mut self, last: Id) -> Option<usize> {
        let index = self.that_has(last)?;
        let stretch = self.stretches.get_mut(index)?;
        let len = last.clock + 1 - stretch.first.clock;
        if len < stretch.len {
            let rest = Stretch {
                first: Id {
                    clock: last.clock + 1,
                    ..last
                },
                len: stretch.len - len,
                before: Some(index),
                after: stretch.after,
            };
            stretch.len = len;
            self.insert(rest);
        }
        Some(index)
    }

    fn that_begins_with(&mut self, first: Id) -> Option<usize> {
        let index = self.that_has(first)?;
        let begins = self.stretches.get(index)?.first.clock;
        match first.clock.checked_sub(1).filter(|_| begins < first.clock) {
            Some(clock) => {
                let before = self.that_ends_with(Id { clock, ..first })?;
                self.stretches.get(before)?.after
            }
            None => Some(index),
        }
    }

    /// The rows, each with its clocks in the order in which they read.
    pub(super) fn all(&self) -> impl Iterator<Item = impl Iterator<Item = (u64, Range<u64>)>> {
        let first = self.stretches.iter();
        let first = first.filter(|stretch| stretch.before.is_none());
        first.map(|first| {
            let after = |stretch: &&Stretch| self.stretches.get(stretch.after?);
            // A row has each stretch once, and not even a crafted update makes a ring: something new
            // only ever goes between two that are next to each other.
            std::iter::successors(Some(first), after).map(|stretch| {
                let Id { client, clock } = stretch.first;
                (client, clock..clock + stretch.len)
            })
        })
    }
}

/// The letters of an update that have certain clocks.
pub(super) struct Letters(BTreeMap<Id, Characters>);

impl Letters {
    /// Only of the texts of which some clock `is_wanted`.
    pub(super) fn read(update: &UpdateScan<'_>, is_wanted: impl Fn(Id, u64) -> bool) -> Self {
        let steps = update.sections.iter().flat_map(Section::steps);
        let letters = steps.filter_map(|(id, step)| match step.holds {
            Holds::Text(text) if is_wanted(id, step.len) => {
                Some((id, Characters::new(text, id.clock)))
            }
            Holds::Text(_)
            | Holds::Gap
            | Holds::Element
            | Holds::TextNode
            | Holds::Mark
            | Holds::Value(_)
            | Holds::Nothing => None,
        });
        Self(letters.collect())
    }

    pub(super) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Those with these clocks, in pieces.
    pub(super) fn get(
        &self,
        client: u64,
        clocks: &Range<u64>,
    ) -> impl Iterator<Item = (Range<u64>, String)> {
        let id = |clock| Id { client, clock };
        let before = self.0.range(..=id(clocks.start)).next_back();
        let first = before.map_or(id(clocks.start), |(first, _)| *first);
        let found = self.0.range(first..id(clocks.end));
        let clocks = clocks.clone();
        found.filter_map(move |(_, characters)| {
            let known = characters.clocks();
            let part = known.start.max(clocks.start)..known.end.min(clocks.end);
            (!part.is_empty()).then(|| {
                let text = characters.get(&part);
                (part, text)
            })
        })
    }
}

#[cfg(test)]
#[path = "late_tests.rs"]
mod tests;
