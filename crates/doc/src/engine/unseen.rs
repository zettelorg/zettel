//! Text that an update kills without its author knowing of it.
//!
//! An update names everything its author deleted. When somebody deletes a block in which another
//! person has typed meanwhile, the block takes that text with it, and the update does not name it:
//! nobody has decided to delete it. The same happens to text that arrives for a block that is gone.

use std::ops::Range;

use super::client::ClientId;
use super::clocks::Clocks;
use super::ranges::{Ranges, contains, of, within, without};
use super::update::{Holds, Section, UpdateScan};

/// A piece of text that nobody has decided to delete: what one client wrote and reads in one go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnseenText {
    /// Who wrote it.
    pub client: ClientId,
    /// The clocks of its UTF-16 units, in the order in which they read.
    pub clocks: Vec<Range<u64>>,
    /// Without its marks.
    pub text: String,
    /// The name of the element that it was directly in.
    pub element: Option<String>,
    /// The attribute `id` of the block that it was in, at the top of the document.
    pub block: Option<String>,
    /// The attribute `id` of the nearest block before that one which was still there.
    pub after: Option<String>,
}

impl UnseenText {
    /// The clock of its first character, which with the client is a name for this piece. Note it
    /// before [`UnseenText::erase`], which can take that character.
    #[must_use]
    pub fn clock(&self) -> u64 {
        self.clocks.first().map_or(0, |range| range.start)
    }

    /// Takes out what its author has deleted after all. Returns whether there was any of it.
    pub fn erase(&mut self, erased: &Erased) -> bool {
        let erased = of(&erased.0, self.client.get());
        let is_left = |clock: &u64| !contains(erased, *clock);
        let clocks: Vec<u64> = self.clocks.iter().cloned().flatten().collect();
        if clocks.iter().all(is_left) {
            return false;
        }
        let units = self.text.encode_utf16().zip(&clocks);
        let left = units.filter(|(_, clock)| is_left(clock));
        let left: Vec<u16> = left.map(|(unit, _)| unit).collect();
        self.text = String::from_utf16_lossy(&left);
        let left =
            |range: &Range<u64>| without(std::slice::from_ref(range), &within(erased, range));
        self.clocks = self.clocks.iter().flat_map(left).collect();
        true
    }

    /// Adds what reads next to it.
    pub(super) fn push(&mut self, clocks: Range<u64>, text: &str) {
        self.text.push_str(text);
        match self.clocks.last_mut() {
            Some(last) if last.end == clocks.start => last.end = clocks.end,
            Some(_) | None => self.clocks.push(clocks),
        }
    }
}

/// What an update deletes by name although it was dead already.
///
/// Mostly two people have deleted the same. But if it died unseen, and somebody has put it back or
/// is about to, then its author wants it gone: see [`UnseenText::erase`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Erased(Ranges);

impl Erased {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether the character with this clock is among it.
    #[must_use]
    pub fn contains(&self, client: ClientId, clock: u64) -> bool {
        contains(of(&self.0, client.get()), clock)
    }

    /// `deleted` is what has just died, and `clocks` what the document had before.
    pub(super) fn find(named: &Ranges, deleted: &Ranges, clocks: &Clocks) -> Self {
        let mut erased = Ranges::new();
        for (client, named) in named {
            let known = within(named, &(0..clocks.of(*client)));
            let dead = without(&known, of(deleted, *client));
            if !dead.is_empty() {
                erased.insert(*client, dead);
            }
        }
        Self(erased)
    }
}

/// Characters by their clocks.
pub(super) struct Characters {
    units: Vec<u16>,
    first: u64,
}

impl Characters {
    pub(super) fn new(text: &str, first: u64) -> Self {
        let units = text.encode_utf16().collect();
        Self { units, first }
    }

    pub(super) fn clocks(&self) -> Range<u64> {
        self.first..self.first + self.units.len() as u64
    }

    /// Those that have these clocks.
    pub(super) fn get(&self, clocks: &Range<u64>) -> String {
        let at = |clock: u64| usize::try_from(clock - self.first).unwrap_or(usize::MAX);
        let units = self.units.get(at(clocks.start)..at(clocks.end));
        String::from_utf16_lossy(units.unwrap_or_default())
    }
}

/// The text that an update brings and a document does not have. What the update deletes again is
/// not among it.
pub(super) fn new_text(update: &UpdateScan<'_>, clocks: &Clocks) -> String {
    let named = update.deletions();
    let mut found = String::new();
    for (id, step) in update.sections.iter().flat_map(Section::steps) {
        let end = id.clock + step.len;
        let new = id.clock.max(clocks.of(id.client))..end;
        let Holds::Text(text) = step.holds else {
            continue;
        };
        if new.is_empty() {
            continue;
        }
        let named = within(of(&named, id.client), &new);
        let characters = Characters::new(text, id.clock);
        for range in without(&[new], &named) {
            found.push_str(&characters.get(&range));
        }
    }
    found
}

#[cfg(test)]
#[path = "unseen_tests.rs"]
mod tests;
