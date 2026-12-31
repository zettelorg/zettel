//! A text word for word. People remember how something was put: "who turned it on" is made of words that
//! are on every page, and yet hardly another page has the four side by side.
//!
//! But a run has to hold most of what was asked for. Many pages have "how to use the", and who asks how
//! to use the printer means none of those.

use std::ops::Range;

use zettel_text::{Pattern, TitleWord, WordEnd, is_unspaced, title_words};

use crate::constants::{VERBATIM_ASKED, VERBATIM_LEAST, VERBATIM_MOST};
use crate::share::{Share, real};
use crate::terms::{Form, Term, Terms, Typing};

/// The words of a query in the order they were typed, the common ones too.
#[derive(Debug, Clone, PartialEq)]
pub struct Wording {
    words: Vec<Pattern>,
    /// What comes before each word, and then before the end.
    before: Vec<Before>,
}

/// What a number of words has in it, from the first one on.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Before {
    /// How many are characters of a text without spaces.
    characters: usize,
    /// What the words that a page has to have weigh.
    weight: f64,
}

impl Wording {
    /// `None` for a text too short to have a wording. Two words can be side by side by chance.
    pub(crate) fn new(text: &str, typing: Typing, terms: &Terms) -> Option<Self> {
        let pattern = |word: &TitleWord| Pattern {
            text: word.text().to_owned(),
            end: WordEnd::Whole,
        };
        let mut words: Vec<Pattern> = title_words(text).words.iter().map(pattern).collect();
        let is_unfinished = typing == Typing::InProgress && !text.ends_with(char::is_whitespace);
        if is_unfinished && let Some(last) = words.last_mut() {
            last.end = WordEnd::Open;
        }
        let mut sum = Before::default();
        let mut before = vec![sum];
        before.extend(words.iter().map(|word| {
            sum.characters += usize::from(is_unspaced(&word.text));
            sum.weight += weight(&word.text, terms);
            sum
        }));
        let wording = Self { words, before };
        let has_wording = !wording.share(0..wording.words.len()).is_none();
        has_wording.then_some(wording)
    }

    /// At most the last one may go on.
    #[must_use]
    pub fn words(&self) -> &[Pattern] {
        &self.words
    }

    /// What it is worth that a text has these of the words side by side.
    #[must_use]
    pub fn share(&self, run: Range<usize>) -> Share {
        let before = |at: usize| self.before.get(at).copied();
        let ends = before(run.start)
            .zip(before(run.end))
            .zip(self.before.last());
        let Some(((start, end), all)) = ends else {
            return Share::NONE;
        };
        // Where nobody writes spaces, each character is one of the words here, and two are about a word.
        let characters = end.characters.saturating_sub(start.characters);
        let words = run.len() - characters + characters.div_ceil(2);
        if words < VERBATIM_LEAST {
            return Share::NONE;
        }
        if end.weight - start.weight < VERBATIM_ASKED * all.weight {
            return Share::NONE;
        }
        Share::of(words.min(VERBATIM_MOST) - 1, VERBATIM_MOST - 1)
    }
}

/// What a word weighs among those that a page has to have.
fn weight(word: &str, terms: &Terms) -> f64 {
    let of = |term: &Term| {
        let words = typed_words(term);
        let is_in = words.iter().any(|typed| is_part(word, typed));
        if is_in {
            term.rarity.get() / real(words.len())
        } else {
            0.0
        }
    };
    terms.required().map(of).sum()
}

/// The words that were typed for a term.
fn typed_words(term: &Term) -> Vec<&str> {
    match (
        &term.typed,
        term.alternatives.first().map(|first| &first.form),
    ) {
        (Some(typed), _) | (None, Some(Form::Word(typed))) => vec![typed.text.as_str()],
        (None, Some(Form::Phrase(words))) => words
            .iter()
            .map(|word| word.pattern.text.as_str())
            .collect(),
        (None, Some(Form::All(words))) => words.iter().map(|word| word.text.as_str()).collect(),
        (None, Some(Form::Stem(_) | Form::Akin(_) | Form::Initials(_)) | None) => Vec::new(),
    }
}

/// Whether `word` is all of a typed one, or one of its characters where nobody writes spaces.
fn is_part(word: &str, typed: &str) -> bool {
    word == typed || (is_unspaced(word) && typed.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Words, typing};

    fn wording(text: &str) -> Option<Wording> {
        among(text, &Words::new(100, &[]))
    }

    fn among(text: &str, words: &Words) -> Option<Wording> {
        Wording::new(text, Typing::InProgress, &typing(text, words))
    }

    #[test]
    fn three_words_are_a_wording_and_more_are_worth_more() {
        assert_eq!(wording("the who"), None);
        assert_eq!(wording("not at once").map(|w| w.words().len()), Some(3));
        let long = wording("to be with you in the end is").expect("many words");
        let of = |words| long.share(0..words).get();
        assert_eq!([of(0), of(2), of(6)], [0.0, 0.0, 0.0]);
        assert_eq!([of(7), of(8)], [1.0, 1.0]);
        let from = |first| long.share(first..7).get();
        assert_eq!([from(5), from(4), from(3), from(2)], [0.0, 0.5, 0.75, 1.0]);
        assert_eq!(long.share(5..99), Share::NONE);
    }

    #[test]
    fn a_run_has_to_hold_most_of_what_was_asked_for() {
        let words = Words::new(
            1_000,
            &[("use", 200), ("printer", 5), ("lena", 5), ("lamp", 5)],
        );
        let share = |text, run| among(text, &words).expect("a wording").share(run).get();
        assert_eq!(share("how to use the printer", 0..4), 0.0);
        assert_eq!(share("how to use the printer", 2..5), 0.5);
        // Common words alone are all that was asked for here.
        assert_eq!(share("how to do this ", 0..3), 0.5);
        // One of two equal words is enough.
        assert_eq!(share("what of the lamp for lena", 0..4), 0.75);
    }

    #[test]
    fn two_characters_without_spaces_are_a_word() {
        assert_eq!(wording("採用 面接"), None);
        assert!(wording("四月の第一週").is_some());
    }

    #[test]
    fn only_a_word_that_is_being_typed_may_go_on() {
        let last = |text| wording(text).and_then(|w| w.words().last().map(|word| word.end));
        assert_eq!(last("who turned it o"), Some(WordEnd::Open));
        assert_eq!(last("who turned it on "), Some(WordEnd::Whole));
    }
}
