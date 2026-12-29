//! Text that an update kills without its author knowing of it.
//!
//! An update names everything its author deleted. When somebody deletes a block in which another
//! person has typed meanwhile, the block takes that text with it, and the update does not name it:
//! nobody has decided to delete it. The same happens to text that arrives for a block that is gone.

use std::ops::Range;

use super::client::ClientId;
use super::clocks::Clocks;
use super::looks::{Look, Looks, Pays};
use super::ranges::{Ranges, contains, of, union, within, without};
use super::update::{Holds, Id, Place, Section, UpdateScan};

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
    /// written as one. What stands between them is no letter.
    Behind,
    /// Anywhere else. Its clock follows that of the letters before it, and its place does not.
    Apart,
}

/// What stands between a string and the letters that an update wrote before it, as the update says where
/// it wrote the two. It is the one place that decides whether they are one text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Between {
    /// Nothing: the string has the last of those letters on its left.
    Nothing,
    /// Marks that the update writes itself, each behind the letters or behind another of them.
    OwnMarks,
    /// What the document had before, none of which is a letter on the page: marks, whoever wrote them,
    /// and what was deleted. The letters have the first of it on their right, and the string the last of
    /// it on its left. A browser writes no mark where the text beside the place has it already, and
    /// writes behind what is deleted there.
    NoLetter,
    /// A letter, or more than can be said to be none.
    Something,
}

impl From<Between> for Stands {
    fn from(between: Between) -> Self {
        match between {
            Between::Nothing | Between::OwnMarks | Between::NoLetter => Self::Behind,
            Between::Something => Self::Apart,
        }
    }
}

/// The document that an update comes to, as it is before.
pub(super) trait Page {
    /// What it has in a text from `first` to `last`, both of which it had before:
    /// [`Between::NoLetter`] when it reads no letter from the one to the other, and
    /// [`Between::Something`] for anything else. To find that out, the text is read up to there, and
    /// that is the look which is paid for.
    ///
    /// It does not say which of the two comes first. A browser names them in their order. A page that
    /// names them the other way round has written its own letters where it says, and no one else's.
    fn shows(&self, first: Id, last: Id, look: Look) -> Between;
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

/// How often the document is asked what stands in it, for one update: each time a text is read up to a
/// place, and whoever sent the update pays for it first ([`Pays`]).
///
/// Not only a string beside a mark takes one of them. Every string and every mark does that has
/// something else on its left than the letters before it and their marks, when those letters have
/// something on their right: the two can be anywhere on the page. After the last look, and after one
/// that is not paid for, each such string begins a text of its own. So an update that writes at more
/// places than this, and then puts a text back beside a mark, has that text taken for another: it is on
/// the page twice in the end, once from its page and once from the server, and never missing.
const MOST_LOOKS: usize = 32;

/// The letters that an update has written last, and what can be behind them without being in between.
struct Written<'a, P> {
    page: &'a P,
    /// What the document may still be asked.
    looks: Looks<'a>,
    /// Whose update it is.
    client: u64,
    /// The clock of the last letter.
    end: Option<u64>,
    /// What the string of that letter has on its right.
    right: Option<Id>,
    /// The marks behind it, each behind that letter or behind another of them.
    marks: Vec<u64>,
}

impl<P: Page> Written<'_, P> {
    /// What stands between the letters and something that has this neighbour on its left.
    fn between(&mut self, left: Option<Id>) -> Between {
        let (Some(left), Some(end)) = (left, self.end) else {
            return Between::Something;
        };
        // Only this update can have written what stands directly behind its letters.
        let is_own = left.client == self.client;
        if is_own && left.clock == end {
            return Between::Nothing;
        }
        if is_own && self.marks.contains(&left.clock) {
            return Between::OwnMarks;
        }
        // Anything else was there before, or the two are nowhere near each other.
        let Some(first) = self.right else {
            return Between::Something;
        };
        // Only then is somebody asked to pay.
        let Some(look) = self.looks.take() else {
            return Between::Something;
        };
        self.page.shows(first, left, look)
    }

    fn mark(&mut self, clock: u64, left: Option<Id>) {
        if self.marks.len() < MOST_MARKS && Stands::from(self.between(left)) == Stands::Behind {
            self.marks.push(clock);
        }
    }

    /// A string with these clocks and these neighbours, as its bytes say.
    fn text(&mut self, clocks: &Range<u64>, left: Option<Id>, right: Option<Id>) -> Stands {
        let stands = Stands::from(self.between(left));
        self.end = Some(clocks.end - 1);
        self.right = right;
        self.marks.clear();
        stands
    }
}

/// The letters of this client that an update brings and a document does not have, in the order of
/// their clocks. `page` is that document, which is read only as often as `pays` has paid for.
pub(super) fn added_text(
    update: &UpdateScan<'_>,
    clocks: &Clocks,
    client: ClientId,
    page: &impl Page,
    pays: &mut dyn Pays,
) -> Vec<AddedText> {
    let client = client.get();
    let known = clocks.of(client);
    let mut added = Vec::new();
    let mut written = Written {
        page,
        looks: Looks::new(MOST_LOOKS, pays),
        client,
        end: None,
        right: None,
        marks: Vec::new(),
    };
    let theirs = update.sections.iter().filter(|part| part.client == client);
    for (id, step) in theirs.flat_map(Section::steps) {
        let clock = id.clock.max(known);
        let clocks = clock..id.clock + step.len;
        // What the document has in part was not written here from its beginning.
        let (left, right) = match step.place {
            Place::Beside { left, right } if id.clock >= known => (left, right),
            Place::Beside { .. }
            | Place::Root
            | Place::In(_)
            | Place::Attribute(..)
            | Place::Nowhere => (None, None),
        };
        match step.holds {
            Holds::Text(text) if !clocks.is_empty() => {
                let stands = written.text(&clocks, left, right);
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

#[cfg(test)]
#[path = "stands_tests.rs"]
mod stands_tests;
