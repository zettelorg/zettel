//! What several unit tests need.

use zettel_text::{WordEnd, inflected};

use crate::quality::is_akin;
use crate::spelling::Speller;
use crate::terms::{Alternative, Form, Terms, Typing};
use crate::understand::understand;
use crate::vocabulary::{Errors, FirstLetter, Similar, Vocabulary};

/// Words with the number of pages that have them. No page has two.
pub(crate) struct Words {
    pages: u32,
    words: Vec<(&'static str, u32)>,
}

impl Words {
    pub(crate) fn new(pages: u32, words: &[(&'static str, u32)]) -> Self {
        Self {
            pages,
            words: words.to_vec(),
        }
    }

    fn sum(&self, is_counted: impl Fn(&str) -> bool) -> u32 {
        let counted = self.words.iter().filter(|(word, _)| is_counted(word));
        counted.map(|(_, pages)| pages).sum()
    }
}

impl Vocabulary for Words {
    fn pages(&self) -> u32 {
        self.pages
    }

    fn count(&self, word: &str, end: WordEnd) -> u32 {
        self.sum(|other| match end {
            WordEnd::Whole => other == word,
            WordEnd::Open => other.starts_with(word),
        })
    }

    fn count_forms(&self, wanted: &str) -> u32 {
        self.sum(|word| inflected(word).as_deref() == Some(wanted))
    }

    fn count_akin(&self, wanted: &str) -> u32 {
        self.sum(|word| is_akin(word, wanted))
    }

    fn similar(&self, word: &str, most: Errors, end: WordEnd, first: FirstLetter) -> Vec<Similar> {
        let mut speller = Speller::new(word, most, end, first);
        let similar = self.words.iter().filter_map(|(word, pages)| {
            Some(Similar {
                word: (*word).to_owned(),
                errors: speller.errors(word)?,
                pages: *pages,
            })
        });
        similar.collect()
    }

    fn ending_with(&self, part: &str) -> Vec<(String, u32)> {
        let longer = self.words.iter().filter(|(word, _)| word.ends_with(part));
        longer
            .map(|(word, pages)| ((*word).to_owned(), *pages))
            .collect()
    }

    fn ending_like(&self, word: &str, most: Errors) -> Vec<Similar> {
        let mut speller = Speller::of_ends(word, most);
        let similar = self.words.iter().filter_map(|(word, pages)| {
            Some(Similar {
                word: (*word).to_owned(),
                errors: speller.errors(word)?,
                pages: *pages,
            })
        });
        similar.collect()
    }
}

pub(crate) fn typing(text: &str, words: &Words) -> Terms {
    understand(text, Typing::InProgress, words).expect("something to look for")
}

/// The alternatives of each term.
pub(crate) fn show(terms: &Terms) -> Vec<Vec<String>> {
    let show = |alternatives: &[Alternative]| alternatives.iter().map(show_alternative).collect();
    let terms = terms.terms.iter();
    terms.map(|term| show(&term.alternatives)).collect()
}

/// `word`, `begin*`, `~stem`, `two+words` in sequence or `both&words`, with the credit in percent if
/// it is not full.
pub(crate) fn show_alternative(alternative: &Alternative) -> String {
    let word = |text: &str, end| match end {
        WordEnd::Whole => text.to_owned(),
        WordEnd::Open => format!("{text}*"),
    };
    let form = match &alternative.form {
        Form::Word(pattern) => word(&pattern.text, pattern.end),
        Form::Stem(stem) => format!("~{stem}"),
        Form::Akin(word) => format!("^{word}"),
        Form::Initials(text) => format!("@{text}"),
        Form::Phrase(words) => {
            let words = words.iter().map(|w| word(&w.pattern.text, w.pattern.end));
            words.collect::<Vec<_>>().join("+")
        }
        Form::All(parts) => {
            let parts = parts.iter().map(|part| word(&part.text, part.end));
            parts.collect::<Vec<_>>().join("&")
        }
    };
    let percent = (alternative.proof.share().get() * 100.0).round();
    if percent < 100.0 {
        format!("{form} {percent}")
    } else {
        form
    }
}
