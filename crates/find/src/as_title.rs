//! A text as a title, before it is a query. Whoever pastes a title means that page, even if a dash or a
//! quote in it would say something else in a query.

use zettel_text::{Need, Pattern, PhraseWord, TitleWord, WordEnd, title_words};

use crate::constants::LEAST_RARITY;
use crate::evidence::Proof;
use crate::quality::Likeness;
use crate::terms::{Alternative, Form, Rarity, Reading, Term, Terms};

/// Which titles a text can be.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AsTitle {
    /// How many words a title has that is this text, or any number if it may go on.
    words: Option<usize>,
    /// What it has to contain as it is written. Only for a text of which the query language would leave
    /// something out.
    written: Option<String>,
}

/// How much of a text the query language reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Language {
    /// It leaves something out, such as an exclusion, or it finds nothing to look for.
    LeavesOut,
    ReadsAll,
}

impl AsTitle {
    /// Titles that are `text`, or with [`WordEnd::Open`] also those that go on. With them, what to look
    /// for: all words in sequence. `None` if the text has no words.
    pub(crate) fn new(text: &str, end: WordEnd, language: Language) -> Option<(Self, Terms)> {
        let words = title_words(text).words;
        let terms = in_sequence(&words, end)?;
        let title = Self {
            words: (end == WordEnd::Whole).then_some(words.len()),
            written: match language {
                Language::LeavesOut => Some(as_written(text)),
                Language::ReadsAll => None,
            },
        };
        Some((title, terms))
    }

    /// Whether `name`, a title of so many words that has the words of the text, is one of these.
    pub(crate) fn may_be(&self, name: &str, words: usize) -> bool {
        self.words.is_none_or(|wanted| wanted == words)
            && self
                .written
                .as_ref()
                .is_none_or(|written| as_written(name).contains(written))
    }
}

/// One term: all words in sequence.
fn in_sequence(words: &[TitleWord], end: WordEnd) -> Option<Terms> {
    let last = words.len().checked_sub(1)?;
    let word = |(offset, word): (usize, &TitleWord)| PhraseWord {
        offset,
        pattern: Pattern {
            text: word.text().to_owned(),
            end: if offset == last { end } else { WordEnd::Whole },
        },
    };
    let form = Form::Phrase(words.iter().enumerate().map(word).collect());
    let term = Term {
        typed: None,
        alternatives: vec![Alternative {
            form,
            proof: Proof::FULL,
        }],
        need: Need::Required,
        pages: 0,
        rarity: Rarity::new(0, 0).at_least(LEAST_RARITY),
    };
    Some(Terms {
        terms: vec![term],
        excluded: Vec::new(),
        reading: Reading::AsTyped,
        likeness: Likeness::Certain,
    })
}

/// A text as it was typed, apart from case and the width of its spaces.
fn as_written(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = words.join(" ");
    words.chars().flat_map(char::to_lowercase).collect()
}
