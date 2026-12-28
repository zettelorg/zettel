//! Text that an update kills without its author knowing of it.
//!
//! An update names everything its author deleted. When somebody deletes a block in which another
//! person has typed meanwhile, the block takes that text with it, and the update does not name it:
//! nobody has decided to delete it. The same happens to text that arrives for a block that is gone.

use std::ops::Range;

use super::client::ClientId;
use super::clocks::Clocks;
use super::ranges::{Ranges, contains, of, union, within, without};
use super::update::{Holds, Place, Section, UpdateScan};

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
        erased.touches(self) && self.remove(of(&erased.0, self.client.get()))
    }

    /// Takes out the characters that have these clocks, because they are on the page again. Returns
    /// whether there was any of them.
    pub fn take_out(&mut self, clocks: &[Range<u64>]) -> bool {
        let client = self.client.get();
        let clocks = union(clocks.iter().map(|range| (client, range.clone())));
        self.remove(of(&clocks, client))
    }

    /// `gone` is sorted.
    fn remove(&mut self, gone: &[Range<u64>]) -> bool {
        let is_touched = |clocks: &Range<u64>| !within(gone, clocks).is_empty();
        if !self.clocks.iter().any(is_touched) {
            return false;
        }
        let clocks = self.clocks.iter().cloned().flatten();
        let units = self.text.encode_utf16().zip(clocks);
        let left = units.filter(|(_, clock)| !contains(gone, *clock));
        let left: Vec<u16> = left.map(|(unit, _)| unit).collect();
        self.text = String::from_utf16_lossy(&left);
        let left = |range: &Range<u64>| without(std::slice::from_ref(range), &within(gone, range));
        self.clocks = self.clocks.iter().flat_map(left).collect();
        true
    }

    /// Roughly the memory that it takes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        const RANGE: usize = size_of::<Range<u64>>();
        let names = [&self.element, &self.block, &self.after];
        let names: usize = names.into_iter().flatten().map(String::capacity).sum();
        let clocks = self.clocks.capacity() * RANGE;
        size_of::<Self>() + self.text.capacity() + names + clocks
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

    /// Whether it has anything of this text. That costs next to nothing, however long the text is.
    #[must_use]
    pub fn touches(&self, text: &UnseenText) -> bool {
        let erased = of(&self.0, text.client.get());
        let mut clocks = text.clocks.iter();
        clocks.any(|clocks| {
            let at = erased.partition_point(|range| range.end <= clocks.start);
            erased.get(at).is_some_and(|range| range.start < clocks.end)
        })
    }

    /// The clocks of one client that are among it, sorted.
    #[must_use]
    pub fn clocks(&self, client: ClientId) -> &[Range<u64>] {
        of(&self.0, client.get())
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

/// Where a string stands when an update writes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// Directly behind the letters that the update has written last: the two read as one text, and were
    /// written as one. There may be marks between them, and nothing else.
    Behind,
    /// Anywhere else. Its clock follows that of the letters before it, and its place does not.
    Apart,
}

/// Letters that an update adds, and the clocks that they have from now on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddedText {
    /// Of the first UTF-16 unit. The others follow without a gap.
    pub clock: u64,
    pub text: String,
    /// Whether it goes on where the one before it ends.
    pub stands: Stands,
}

/// A text has few marks. A string behind more of them than this begins a text of its own.
const MOST_MARKS: usize = 32;

/// The letters that an update has written last, and what can be behind them without being in between.
#[derive(Default)]
struct Written {
    /// The clock of the last letter.
    end: Option<u64>,
    /// The marks behind it, each behind that letter or behind another of them.
    marks: Vec<u64>,
}

impl Written {
    /// Whether what has this neighbour on its left stands directly behind the letters.
    fn is_before(&self, left: Option<u64>) -> bool {
        left.is_some_and(|left| self.end == Some(left) || self.marks.contains(&left))
    }

    fn mark(&mut self, clock: u64, left: Option<u64>) {
        if self.marks.len() < MOST_MARKS && self.is_before(left) {
            self.marks.push(clock);
        }
    }

    fn text(&mut self, clocks: &Range<u64>, left: Option<u64>) -> Stands {
        let stands = match self.is_before(left) {
            true => Stands::Behind,
            false => Stands::Apart,
        };
        self.end = Some(clocks.end - 1);
        self.marks.clear();
        stands
    }
}

/// The letters of this client that an update brings and a document does not have, in the order of
/// their clocks.
pub(super) fn added_text(
    update: &UpdateScan<'_>,
    clocks: &Clocks,
    client: ClientId,
) -> Vec<AddedText> {
    let client = client.get();
    let known = clocks.of(client);
    let mut added = Vec::new();
    let mut written = Written::default();
    let theirs = update.sections.iter().filter(|part| part.client == client);
    for (id, step) in theirs.flat_map(Section::steps) {
        let clock = id.clock.max(known);
        let clocks = clock..id.clock + step.len;
        // What the document has in part was not written here from its beginning.
        let left = match step.place {
            Place::Beside {
                left: Some(left), ..
            } if left.client == client && id.clock >= known => Some(left.clock),
            Place::Beside { .. }
            | Place::Root
            | Place::In(_)
            | Place::Attribute(..)
            | Place::Nowhere => None,
        };
        match step.holds {
            Holds::Text(text) if !clocks.is_empty() => {
                let stands = written.text(&clocks, left);
                let text = Characters::new(text, id.clock).get(&clocks);
                added.push(AddedText {
                    clock,
                    text,
                    stands,
                });
            }
            Holds::Mark if !clocks.is_empty() => written.mark(id.clock, left),
            Holds::Text(_)
            | Holds::Mark
            | Holds::Gap
            | Holds::Element
            | Holds::TextNode
            | Holds::Value(_)
            | Holds::Nothing => {}
        }
    }
    added
}

#[cfg(test)]
#[path = "unseen_tests.rs"]
mod tests;
