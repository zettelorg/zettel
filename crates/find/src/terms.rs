//! What a query means: for each typed word, everything that may stand for it.

use zettel_text::{Need, Pattern, PhraseWord, WordEnd};

use crate::constants::{RARE_ONE_IN, RARE_PAGES};
use crate::quality::Likeness;
use crate::share::Share;

/// A query, understood.
#[derive(Debug, Clone, PartialEq)]
pub struct Terms {
    /// Never empty, and at most [`TERMS`](crate::constants::TERMS).
    pub terms: Vec<Term>,
    /// A page with one of these is no result.
    pub excluded: Vec<Form>,
    pub reading: Reading,
    /// Which other forms of a typed word count in a title.
    pub likeness: Likeness,
}

/// How the text was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reading {
    AsTyped,
    /// It made no sense, but this does, which the same keys give on another keyboard layout.
    OtherLayout(String),
}

/// One thing a page should have.
#[derive(Debug, Clone, PartialEq)]
pub struct Term {
    /// The word, if this is a single one outside quotes. Only such a word may be spelled otherwise.
    pub typed: Option<Pattern>,
    /// What answers the term. What was typed is always one of them.
    pub alternatives: Vec<Alternative>,
    pub need: Need,
    /// The most pages that one of them has.
    pub pages: u32,
    pub rarity: Rarity,
}

/// Something that may stand for what was typed, and how much of a full answer it is.
#[derive(Debug, Clone, PartialEq)]
pub struct Alternative {
    pub form: Form,
    pub credit: Share,
}

/// Something that a page can have.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Form {
    Word(Pattern),
    /// Any word with this stem.
    Stem(String),
    /// Words at fixed distances.
    Phrase(Vec<PhraseWord>),
    /// All of these words, in any place.
    All(Vec<Pattern>),
}

/// How much a term says about what is wanted: more if few pages have it.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Rarity(f64);

/// How a query ends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Typing {
    /// Its last word may be unfinished.
    InProgress,
    Finished,
}

impl Terms {
    /// The terms that a page has to have.
    pub fn required(&self) -> impl Iterator<Item = &Term> {
        self.terms.iter().filter(|term| term.is_required())
    }

    /// Leaves only the rarest of the required terms that any page has. The others may still help. `None` if
    /// no page has any.
    pub(crate) fn ask_for_rarest(&mut self) -> Option<()> {
        let required = self.terms.iter_mut().filter(|term| term.is_required());
        let mut required: Vec<&mut Term> = required.collect();
        let known = required
            .iter()
            .enumerate()
            .filter(|(_, term)| term.pages > 0);
        let (rarest, _) = known.min_by_key(|(_, term)| term.pages)?;
        for (_, term) in required
            .iter_mut()
            .enumerate()
            .filter(|(at, _)| *at != rarest)
        {
            term.need = Need::Optional;
        }
        Some(())
    }
}

impl Alternative {
    pub(crate) fn word(text: impl Into<String>, end: WordEnd, credit: Share) -> Self {
        let text = text.into();
        Self {
            form: Form::Word(Pattern { text, end }),
            credit,
        }
    }

    /// Whole words, side by side.
    pub(crate) fn phrase(words: &[&str], credit: Share) -> Self {
        let words = words.iter().enumerate().map(|(offset, text)| PhraseWord {
            offset,
            pattern: Pattern {
                text: (*text).to_owned(),
                end: WordEnd::Whole,
            },
        });
        Self {
            form: Form::Phrase(words.collect()),
            credit,
        }
    }
}

impl Term {
    #[must_use]
    pub fn is_required(&self) -> bool {
        self.need == Need::Required
    }

    pub(crate) fn offer(&mut self, alternative: Alternative) {
        if !self.alternatives.contains(&alternative) {
            self.alternatives.push(alternative);
        }
    }
}

impl Rarity {
    /// The rarity of what `pages` pages have, of `all`.
    #[must_use]
    pub fn new(pages: u32, all: u32) -> Self {
        let (with, all) = (f64::from(pages), f64::from(all));
        let without = (all - with + 0.5).max(0.5);
        Self((without / (with + 0.5)).ln_1p())
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    /// This rarity, or `least` if that is more.
    pub(crate) fn at_least(self, least: f64) -> Self {
        Self(self.0.max(least))
    }
}

/// Whether so few of all pages have a word that it may be a misspelling.
pub(crate) fn is_rare(pages: u32, all: u32) -> bool {
    pages <= RARE_PAGES.max(all / RARE_ONE_IN)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rare_words_weigh_more() {
        let rarity = |pages| Rarity::new(pages, 1_000).get();
        assert!(rarity(0) > rarity(1) && rarity(1) > rarity(500));
        // Even a word on every page weighs something.
        assert!(rarity(1_000) > 0.0 && rarity(2_000) > 0.0);
    }

    #[test]
    fn what_is_rare_depends_on_the_workspace() {
        assert!(is_rare(5, 100) && !is_rare(6, 100));
        assert!(is_rare(50, 100_000) && !is_rare(51, 100_000));
    }
}
