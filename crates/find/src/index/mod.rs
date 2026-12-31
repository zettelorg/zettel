//! The titles one person can read, and finding them without a request.

mod candidates;
mod lexicon;
mod marks;
mod personal;
mod row;
mod search;

use std::collections::BTreeMap;

use zettel_text::WordEnd;

use crate::found::FoundBy;
use crate::score::{Days, Visits, Whole};
use crate::spelling::Speller;
use crate::stage::Certainty;
use crate::vocabulary::{Errors, FirstLetter, Similar, Vocabulary};

pub use marks::Mark;

use lexicon::{Known, Lexicon, Slot};
use personal::Personal;
use row::Row;

/// A page to be found by its title.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleRow {
    /// Chosen by the caller, who gets it back in a [`TitleHit`]. No two rows share one, and the lower
    /// of two comes first if nothing else decides.
    pub number: u32,
    pub title: String,
    /// What else the page is called. Each counts like the title.
    pub names: Vec<String>,
    /// Since the last edit.
    pub age: Days,
    /// The number of the row of the page it is in, if the reader can open that one too. Its title,
    /// and those further up, answer weakly what the page does not have itself.
    pub above: Option<u32>,
}

/// A page that was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleHit {
    /// The number of its [`TitleRow`].
    pub number: u32,
    /// The title, or one of [`TitleRow::names`].
    pub by: FoundBy,
    /// What to highlight in that title or name, in order. Neither overlap nor touch.
    pub marks: Vec<Mark>,
    /// Whether the title has all that was typed. A word that is only in the texts looks misspelled here, so
    /// a guess should give way to pages that have it.
    pub certainty: Certainty,
    /// How much of what was typed it was found by. A guess can have every word, each taken for the one that was typed, or
    /// lack some.
    pub whole: Whole,
}

/// A row while searching. No two have the same number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Numbered {
    number: u32,
    slot: Slot,
}

/// Finds pages by their titles while somebody types.
///
/// It holds what one person can read and nothing else, which makes it the [`Vocabulary`] of that
/// person too.
#[derive(Debug, Default)]
pub struct TitleIndex {
    lexicon: Lexicon,
    rows: Vec<Option<Row>>,
    slots: BTreeMap<u32, Slot>,
    /// The places in `rows` that are empty.
    free: Vec<Slot>,
    personal: Personal,
}

impl TitleIndex {
    /// Forgets every row and takes these. What [`Self::personal`] said stays.
    pub fn replace(&mut self, rows: impl IntoIterator<Item = TitleRow>) {
        *self = Self {
            personal: std::mem::take(&mut self.personal),
            ..Self::default()
        };
        let mut known = Known::default();
        let rows = rows.into_iter();
        self.rows.reserve_exact(rows.size_hint().0);
        for row in rows {
            self.add(row, &mut |lexicon, word| {
                lexicon.add_unsorted(word, &mut known)
            });
        }
        self.lexicon.sort();
    }

    /// Adds or replaces the rows of `changed`, and takes away those whose number is in `removed`.
    pub fn patch(
        &mut self,
        changed: impl IntoIterator<Item = TitleRow>,
        removed: impl IntoIterator<Item = u32>,
    ) {
        for number in removed {
            self.remove(number);
        }
        for row in changed {
            self.add(row, &mut Lexicon::add);
        }
    }

    /// Takes the pages that the person opened lately, and the favourites, in place of what it had.
    pub fn personal(
        &mut self,
        recent: impl IntoIterator<Item = (u32, Visits)>,
        favourites: impl IntoIterator<Item = u32>,
    ) {
        self.personal = Personal::new(recent, favourites);
        for row in self.rows.iter_mut().flatten() {
            row.stands(&self.personal);
        }
    }

    fn add(
        &mut self,
        row: TitleRow,
        intern: &mut dyn FnMut(&mut Lexicon, &str) -> lexicon::WordId,
    ) {
        self.remove(row.number);
        let number = row.number;
        let row = Row::new(row, &self.personal, &mut |word| {
            intern(&mut self.lexicon, word)
        });
        let words: Vec<_> = row.words().collect();
        let slot = match self.free.pop() {
            Some(slot) => slot,
            None => {
                self.rows.push(None);
                Slot::try_from(self.rows.len() - 1).unwrap_or(Slot::MAX)
            }
        };
        let Some(place) = place(slot).and_then(|at| self.rows.get_mut(at)) else {
            return;
        };
        *place = Some(row);
        self.slots.insert(number, slot);
        for word in words {
            self.lexicon.link(word, slot);
        }
    }

    fn remove(&mut self, number: u32) {
        let Some(slot) = self.slots.remove(&number) else {
            return;
        };
        self.free.push(slot);
        let row = place(slot).and_then(|at| self.rows.get_mut(at)?.take());
        for word in row.iter().flat_map(Row::words) {
            self.lexicon.unlink(word, slot);
        }
    }

    fn row(&self, slot: Slot) -> Option<&Row> {
        self.rows.get(place(slot)?)?.as_ref()
    }
}

/// A slot as a place in a list.
fn place(slot: Slot) -> Option<usize> {
    usize::try_from(slot).ok()
}

impl Vocabulary for TitleIndex {
    fn pages(&self) -> u32 {
        u32::try_from(self.slots.len()).unwrap_or(u32::MAX)
    }

    fn count(&self, word: &str, end: WordEnd) -> u32 {
        let ids = self.lexicon.matching(word, end).iter().copied();
        self.lexicon.count(ids).min(self.pages())
    }

    fn count_forms(&self, stem: &str) -> u32 {
        self.lexicon.count_forms(stem).min(self.pages())
    }

    fn count_akin(&self, word: &str) -> u32 {
        self.lexicon.count_akin(word).min(self.pages())
    }

    fn similar(&self, word: &str, most: Errors, end: WordEnd, first: FirstLetter) -> Vec<Similar> {
        self.lexicon.similar(Speller::new(word, most, end, first))
    }

    /// None. Each word of a title is compared with what was typed, and all with it inside are found.
    fn ending_with(&self, _part: &str) -> Vec<(String, u32)> {
        Vec::new()
    }

    fn ending_like(&self, word: &str, most: Errors) -> Vec<Similar> {
        self.lexicon.similar(Speller::of_ends(word, most))
    }
}

#[cfg(test)]
mod above_tests;
#[cfg(test)]
mod guess_tests;
#[cfg(test)]
mod tests;
