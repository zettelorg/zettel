//! A text word for word. People remember how something was put: "who turned it on" is made of words that
//! are on every page, and yet hardly another page has the four side by side.

use std::ops::Range;

use zettel_text::{Pattern, TitleWord, WordEnd, is_unspaced, title_words};

use crate::constants::{VERBATIM_LEAST, VERBATIM_MOST};
use crate::share::Share;
use crate::terms::Typing;

/// The words of a query in the order they were typed, the common ones too.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wording {
    words: Vec<Pattern>,
    /// How many of the words before each one are characters of a text without spaces, and then all of them.
    characters: Vec<usize>,
}

impl Wording {
    /// `None` for a text too short to have a wording. Two words can be side by side by chance.
    pub(crate) fn new(text: &str, typing: Typing) -> Option<Self> {
        let pattern = |word: &TitleWord| Pattern {
            text: word.text().to_owned(),
            end: WordEnd::Whole,
        };
        let mut words: Vec<Pattern> = title_words(text).words.iter().map(pattern).collect();
        let is_unfinished = typing == Typing::InProgress && !text.ends_with(char::is_whitespace);
        if is_unfinished && let Some(last) = words.last_mut() {
            last.end = WordEnd::Open;
        }
        let mut count = 0;
        let mut characters = vec![count];
        characters.extend(words.iter().map(|word| {
            count += usize::from(is_unspaced(&word.text));
            count
        }));
        let wording = Self { words, characters };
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
        let before = |at: usize| self.characters.get(at).copied();
        let Some((start, end)) = before(run.start).zip(before(run.end)) else {
            return Share::NONE;
        };
        // Where nobody writes spaces, each character is one of the words here, and two are about a word.
        let characters = end.saturating_sub(start);
        let words = run.len() - characters + characters.div_ceil(2);
        if words < VERBATIM_LEAST {
            return Share::NONE;
        }
        Share::of(words.min(VERBATIM_MOST) - 1, VERBATIM_MOST - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wording(text: &str) -> Option<Wording> {
        Wording::new(text, Typing::InProgress)
    }

    #[test]
    fn three_words_are_a_wording_and_more_are_worth_more() {
        assert_eq!(wording("the who"), None);
        assert_eq!(wording("not at once").map(|w| w.words().len()), Some(3));
        let long = wording("what is it like to be with you").expect("many words");
        let of = |words| long.share(0..words).get();
        assert_eq!(
            [of(0), of(2), of(3), of(4), of(5), of(8)],
            [0.0, 0.0, 0.5, 0.75, 1.0, 1.0]
        );
        assert_eq!(long.share(5..8), long.share(0..3));
        assert_eq!(long.share(5..99), Share::NONE);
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
