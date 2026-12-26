//! Counting typing errors.

use zettel_text::WordEnd;

use crate::vocabulary::{Errors, FirstLetter};

/// Compares one typed word with many others.
///
/// An error is a letter left out, added or replaced, or two neighbours swapped.
#[derive(Debug)]
pub struct Speller {
    typed: Vec<char>,
    /// The first letter that the other word has to have, if any will not do.
    first: Option<char>,
    most: u16,
    end: WordEnd,
    direction: Direction,
    /// The errors between each beginning of the typed word and the beginning of the other word that
    /// was read so far; then the same for the beginnings one and two letters shorter.
    rows: [Vec<u16>; 3],
}

/// From where words are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Forwards,
    Backwards,
}

impl Speller {
    #[must_use]
    pub fn new(typed: &str, most: Errors, end: WordEnd, first: FirstLetter) -> Self {
        let first = match first {
            FirstLetter::Same => typed.chars().next(),
            FirstLetter::Any => None,
        };
        Self::reading(
            (first, typed.chars().collect()),
            most,
            end,
            Direction::Forwards,
        )
    }

    /// Compares the typed word with the best end of each other word.
    #[must_use]
    pub fn of_ends(typed: &str, most: Errors) -> Self {
        let typed = typed.chars().rev().collect();
        Self::reading((None, typed), most, WordEnd::Open, Direction::Backwards)
    }

    fn reading(
        (first, typed): (Option<char>, Vec<char>),
        most: Errors,
        end: WordEnd,
        direction: Direction,
    ) -> Self {
        let row = vec![0; typed.len() + 1];
        Self {
            typed,
            first,
            most: u16::from(most.count()),
            end,
            direction,
            rows: [row.clone(), row.clone(), row],
        }
    }

    /// The errors between the typed word and `word`, or for [`WordEnd::Open`] its best beginning,
    /// or its best end.
    /// `None` if there are none or too many.
    pub fn errors(&mut self, word: &str) -> Option<Errors> {
        if self.first.is_some() && self.first != word.chars().next() {
            return None;
        }
        let most = usize::from(self.most);
        // The shortest and the longest word there can be, without counting letters for most words:
        // a letter takes at least one byte and at most four.
        if (word.len() + most) < self.typed.len() {
            return None;
        }
        if self.end == WordEnd::Whole && word.len() > (self.typed.len() + most) * 4 {
            return None;
        }
        let errors = match self.direction {
            Direction::Forwards => self.distance(word.chars()),
            Direction::Backwards => self.distance(word.chars().rev()),
        };
        match errors? {
            1 => Some(Errors::One),
            2 => Some(Errors::Two),
            _ => None,
        }
    }

    fn distance(&mut self, word: impl Iterator<Item = char>) -> Option<u16> {
        for (count, errors) in (0..).zip(&mut self.rows[0]) {
            *errors = count;
        }
        let mut best = self.last();
        let mut before = None;
        for (at, letter) in (1..).zip(word) {
            let least = self.read(at, letter, before);
            before = Some(letter);
            best = best.min(self.last());
            // What follows can only add errors. A swap reaches back one row, and costs one.
            if least > self.most {
                return (self.end == WordEnd::Open && best <= self.most).then_some(best);
            }
        }
        let errors = match self.end {
            WordEnd::Whole => self.last(),
            WordEnd::Open => best,
        };
        (errors <= self.most).then_some(errors)
    }

    /// The errors of the whole typed word so far.
    fn last(&self) -> u16 {
        self.rows[0].last().copied().unwrap_or_default()
    }

    /// Reads the letter number `at` of the other word, and returns the least errors in its row.
    fn read(&mut self, at: u16, letter: char, before: Option<char>) -> u16 {
        self.rows.rotate_right(1);
        let [row, last, second_last] = &mut self.rows;
        let mut left = at;
        let mut least = at;
        let mut diagonal = last.first().copied().unwrap_or(u16::MAX);
        if let Some(first) = row.first_mut() {
            *first = at;
        }
        let mut typed_before = None;
        let cells = row.iter_mut().zip(last.iter()).skip(1);
        for (index, ((cell, above), typed)) in cells.zip(&self.typed).enumerate() {
            let replaced = diagonal.saturating_add(u16::from(*typed != letter));
            let mut errors = replaced.min(left.min(*above).saturating_add(1));
            if before == Some(*typed) && typed_before == Some(letter) {
                // `index` letters of the typed word are before this one, the last of them swapped.
                let swapped = index.checked_sub(1).and_then(|at| second_last.get(at));
                errors = errors.min(swapped.map_or(u16::MAX, |errors| errors.saturating_add(1)));
            }
            *cell = errors;
            least = least.min(errors);
            (left, diagonal, typed_before) = (errors, *above, Some(*typed));
        }
        least
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn errors(typed: &str, word: &str, end: WordEnd) -> Option<u8> {
        let found = Speller::new(typed, Errors::Two, end, FirstLetter::Any).errors(word);
        found.map(Errors::count)
    }

    #[test]
    fn typing_errors_are_counted() {
        for (typed, word, whole, open) in [
            ("espresso", "espresso", None, None),
            ("expresso", "espresso", Some(1), Some(1)),
            ("lasanga", "lasagna", Some(1), Some(1)),
            ("lasanga", "lasagne", Some(2), Some(2)),
            ("recieve", "receive", Some(1), Some(1)),
            ("insurence", "insurance", Some(1), Some(1)),
            ("insurence", "insurances", Some(2), Some(1)),
            ("acknolwedg", "acknowledgements", None, Some(1)),
            ("acknow", "acknowledgements", None, None),
            ("bck", "backup", None, Some(1)),
            ("прект", "проект", Some(1), Some(1)),
            ("abcd", "wxyz", None, None),
            ("abcd", "", None, None),
        ] {
            assert_eq!(errors(typed, word, WordEnd::Whole), whole, "{typed} {word}");
            assert_eq!(errors(typed, word, WordEnd::Open), open, "{typed} {word}…");
        }
    }

    #[test]
    fn long_words_are_compared_too() {
        for length in [253, 254, 255, 256, 400] {
            let word = "x".repeat(length);
            for (typed, count) in [(word.clone(), None), (word.replacen('x', "y", 1), Some(1))] {
                assert_eq!(errors(&typed, &word, WordEnd::Whole), count, "{length}");
            }
            assert_eq!(errors("xxxxy", &word, WordEnd::Open), Some(1), "{length}");
            assert_eq!(errors(&word, "xx", WordEnd::Whole), None, "{length}");
        }
    }

    /// The same by its definition: whether `typed` becomes `word` with at most `most` edits, none of
    /// which touches a letter twice.
    fn is_within(typed: &[char], word: &[char], most: u8) -> bool {
        match (typed, word) {
            ([a, typed @ ..], [b, word @ ..]) if a == b => is_within(typed, word, most),
            ([], []) => true,
            _ if most == 0 => false,
            _ => {
                let less = most - 1;
                let swapped = matches!((typed, word), ([a, b, ..], [c, d, ..]) if a == d && b == c);
                (!typed.is_empty() && is_within(&typed[1..], word, less))
                    || (!word.is_empty() && is_within(typed, &word[1..], less))
                    || (!typed.is_empty()
                        && !word.is_empty()
                        && is_within(&typed[1..], &word[1..], less))
                    || (swapped && is_within(&typed[2..], &word[2..], less))
            }
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(5_000))]

        #[test]
        fn the_count_is_the_least_number_of_edits(typed in "[abд]{1,7}", word in "[abд]{0,8}") {
            let [a, b] = [&typed, &word].map(|text| text.chars().collect::<Vec<_>>());
            let count = |word: &[char]| (0..=2).find(|most| is_within(&a, word, *most));
            prop_assert_eq!(errors(&typed, &word, WordEnd::Whole), count(&b).filter(|n| *n > 0));
            let best = (0..=b.len()).filter_map(|end| count(&b[..end])).min();
            prop_assert_eq!(errors(&typed, &word, WordEnd::Open), best.filter(|n| *n > 0));
            let same = Speller::new(&typed, Errors::Two, WordEnd::Open, FirstLetter::Same).errors(&word);
            let is_same = a.first() == b.first();
            prop_assert_eq!(same.map(Errors::count), best.filter(|n| *n > 0 && is_same));
        }

        #[test]
        fn a_speller_forgets_the_last_word(typed in "[ab]{1,6}", words in prop::collection::vec("[ab]{0,7}", 1..5)) {
            let mut speller = Speller::new(&typed, Errors::Two, WordEnd::Whole, FirstLetter::Any);
            for word in &words {
                prop_assert_eq!(speller.errors(word).map(Errors::count), errors(&typed, word, WordEnd::Whole));
            }
        }
    }
}
