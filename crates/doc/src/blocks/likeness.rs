//! How much two texts say the same, to find out which one became which.
//!
//! Whoever types in a paragraph stays in whatever it is taken for, so a wrong pair takes their text to a place that
//! has nothing to do with it.

use zettel_api::Inline;

use super::difference::is_letter;

/// Characters from each end that are looked at, and words.
const ENOUGH: usize = 200;

/// Shorter texts have too few words to say what they are about.
const TELLING_WORDS: usize = 5;

/// A text, read once for all that it is compared with.
#[derive(Debug, Default)]
pub(crate) struct Traits {
    chars: Vec<char>,
    /// The words without regard to their case and their order, each with its length. Sorted.
    words: Vec<(String, usize)>,
}

impl Traits {
    pub(crate) fn of(text: impl Iterator<Item = char>) -> Self {
        let chars: Vec<char> = text.collect();
        let words = chars.chunk_by(|a, b| is_letter(*a) && is_letter(*b));
        let words = words.filter(|word| word.iter().any(|c| c.is_alphanumeric()));
        let named = |word: &[char]| {
            let lower = word.iter().flat_map(|c| c.to_lowercase());
            (lower.collect::<String>(), word.len())
        };
        let mut words: Vec<_> = words.take(ENOUGH).map(named).collect();
        words.sort_unstable();
        Self { chars, words }
    }

    fn of_line(line: &[Inline]) -> Self {
        let text = line.iter().map(|inline| match inline {
            Inline::Text { text, .. } => text.as_str(),
            Inline::LineBreak => "\n",
            Inline::Mention { .. } | Inline::PageLink { .. } => "\u{fffc}",
        });
        Self::of(text.flat_map(str::chars))
    }

    pub(crate) fn text(&self) -> &[char] {
        &self.chars
    }

    /// How many letters can stay if one becomes the other: what both begin and end with, or the words that both
    /// have, whichever is more.
    pub(crate) fn alike(&self, other: &Self) -> usize {
        self.same_ends(other).max(self.same_words(other))
    }

    /// Whether they are two texts that have nothing to do with each other. Of a few words that is never said: with one
    /// of them corrected there can be nothing left that is the same.
    pub(crate) fn is_another(&self, other: &Self) -> bool {
        let shorter = self.words.len().min(other.words.len());
        let letters = |text: &Self| text.words.iter().map(|(_, len)| len).sum::<usize>();
        let fewer = letters(self).min(letters(other));
        shorter >= TELLING_WORDS && self.alike(other) * 4 < fewer
    }

    fn same_ends(&self, other: &Self) -> usize {
        let (a, b) = (&self.chars, &other.chars);
        let is_same = |(a, b): &(&char, &char)| a == b;
        let shorter = a.len().min(b.len());
        let top = a.iter().zip(b).take(ENOUGH).take_while(is_same).count();
        let room = (shorter - top).min(ENOUGH);
        let from_bottom = a.iter().rev().zip(b.iter().rev());
        top + from_bottom.take(room).take_while(is_same).count()
    }

    fn same_words(&self, other: &Self) -> usize {
        let (mut a, mut b) = (self.words.as_slice(), other.words.as_slice());
        let mut same = 0;
        while let ([first, rest @ ..], [second, others @ ..]) = (a, b) {
            if first == second {
                same += first.1;
            }
            (a, b) = (
                if first <= second { rest } else { a },
                if second <= first { others } else { b },
            );
        }
        same
    }
}

/// A row of a table, to be compared with others cell by cell.
pub(crate) struct RowTraits {
    cells: Vec<Traits>,
    whole: Traits,
}

impl RowTraits {
    pub(crate) fn of<'a>(cells: impl Iterator<Item = &'a [Inline]>) -> Self {
        let cells: Vec<_> = cells.map(Traits::of_line).collect();
        let with_a_gap = |cell: &'_ Traits| [cell.text(), &[' ']].concat();
        let whole = Traits::of(cells.iter().flat_map(with_a_gap));
        Self { cells, whole }
    }

    /// How much can stay if one row becomes the other. A cell that is the same counts even if there is nothing in it.
    /// `None` if the rows have nothing to do with each other.
    pub(crate) fn alike(&self, other: &Self) -> Option<u32> {
        if self.whole.is_another(&other.whole) {
            return None;
        }
        let cells = self.cells.iter().zip(&other.cells);
        let value = |(a, b): (&Traits, &Traits)| usize::from(a.text() == b.text()) + 2 * a.alike(b);
        // Many of them are added up.
        Some(u32::try_from(cells.map(value).sum::<usize>()).map_or(1 << 16, |sum| sum.min(1 << 16)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn alike(a: &str, b: &str) -> usize {
        let (a, b) = (Traits::of(a.chars()), Traits::of(b.chars()));
        assert_eq!(a.alike(&b), b.alike(&a));
        assert_eq!(a.is_another(&b), b.is_another(&a));
        a.alike(&b)
    }

    fn is_another(a: &str, b: &str) -> bool {
        Traits::of(a.chars()).is_another(&Traits::of(b.chars()))
    }

    #[test]
    fn a_text_is_known_by_its_words_and_by_its_ends() {
        assert_eq!(alike("", ""), 0);
        assert_eq!(alike("same", "same"), 4);
        // One word that has got a letter.
        assert_eq!(alike("three", "threes"), 5);
        // Both ends are other ones, and the words between them are not.
        assert_eq!(alike("Buy milk and bread", "Please buy milk and"), 10);
        assert_eq!(alike("one two", "two one"), 6);
        // Each word counts as often as both have it.
        assert_eq!(alike("x a a a y", "z a a w"), 2);
    }

    #[test]
    fn a_text_is_another_one_when_nearly_nothing_is_the_same() {
        let milk = "Remember to buy the milk and the bread on Monday.";
        assert!(is_another(
            milk,
            "The train to Oslo leaves at nine from the main station."
        ));
        assert!(!is_another(
            milk,
            "Please remember to buy milk and bread tomorrow?"
        ));
        assert!(!is_another(milk, "Bread"));
        assert!(!is_another("Milk", "Bread"));
        // Written without spaces between the words.
        assert!(is_another("今日は雨が降ります", "電車は九時に出発する"));
    }
}
