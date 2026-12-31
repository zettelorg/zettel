//! Adding up how well a page answers a query, term by term.

use crate::constants::OPTIONAL;
use crate::score::{InText, Outlook};
use crate::share::Share;
use crate::terms::{Term, Terms};

/// The average over the terms, in which a rare one counts for more.
///
/// It is the average of those that a page has to have. The others add a little, and a page without them is
/// no worse for it.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Mean {
    required: f64,
    optional: f64,
}

impl Mean {
    /// Adds `share` for a term.
    pub fn add(&mut self, share: f64, term: &Term) {
        let part = if term.is_required() {
            &mut self.required
        } else {
            &mut self.optional
        };
        *part += share * term.rarity.get();
    }

    #[must_use]
    pub fn get(self, terms: &Terms) -> f64 {
        let all: f64 = terms.required().map(|term| term.rarity.get()).sum();
        if all > 0.0 {
            self.required / all + OPTIONAL * (self.optional / all).min(1.0)
        } else {
            0.0
        }
    }

    /// The same without the optional ones.
    #[must_use]
    pub fn of_required(self, terms: &Terms) -> Share {
        let optional = 0.0;
        Share::new(Self { optional, ..self }.get(terms))
    }
}

/// What the words of a title are about to be worth, before it is read.
#[derive(Debug, Clone, Copy, Default)]
pub struct Tally {
    mean: Mean,
    /// How many of its words answer a term.
    words: usize,
    /// The latest term it has, counted from 1, and its part in the two above.
    latest: (usize, Share, usize),
}

impl Tally {
    /// Counts an answer of so many words to the term with this number, counted from 1. Only the best to
    /// each term counts, and the first of equal ones, as in [`match_title`](crate::match_title). All answers
    /// to one term come before those to the next.
    pub fn add(&mut self, number: usize, term: &Term, (share, words): (Share, usize)) {
        if self.latest.0 != number {
            self.latest = (number, Share::NONE, 0);
        }
        let (_, before, words_before) = self.latest;
        if share > before {
            self.mean.add(share.get() - before.get(), term);
            self.words = (self.words + words).saturating_sub(words_before);
            self.latest = (number, share, words);
        }
    }

    /// The number of the latest term that was answered, counted from 1. 0 if none was.
    #[must_use]
    pub const fn latest(&self) -> usize {
        self.latest.0
    }

    /// What is to be expected of a page whose title has `named` words, and that has `present` of what was
    /// asked for at all.
    #[must_use]
    pub fn outlook(
        &self,
        terms: &Terms,
        named: usize,
        (above, body): (Mean, Option<InText>),
        present: Share,
    ) -> Outlook {
        Outlook {
            title: self.mean.get(terms),
            coverage: Share::of(self.words, named.max(terms.terms.len())),
            above: above.get(terms),
            body,
            present,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Words, typing};

    #[test]
    fn a_common_word_helps_a_little_and_does_no_harm() {
        let words = Words::new(1_000, &[("war", 5), ("the", 900), ("diary", 5)]);
        let terms = typing("the diary ", &words);
        let [the, diary] = terms.terms.as_slice() else {
            panic!("two terms");
        };
        let of = |shares: &[(f64, &Term)]| {
            let mut mean = Mean::default();
            shares
                .iter()
                .for_each(|(share, term)| mean.add(*share, term));
            mean.get(&terms)
        };
        assert_eq!(of(&[(1.0, diary)]), 1.0);
        let with = of(&[(1.0, the), (1.0, diary)]);
        assert!(with > 1.0 && with < 1.02, "{with}");
        // However many and rare they are, they never make up for what was asked for.
        let many: Vec<_> = std::iter::repeat_n((1.0, the), 1_000).collect();
        assert_eq!(of(&many), OPTIONAL);
    }

    #[test]
    fn only_the_best_answer_to_a_term_counts() {
        let terms = typing("oil lamp ", &Words::new(100, &[("oil", 1), ("lamp", 1)]));
        let [oil, lamp] = terms.terms.as_slice() else {
            panic!("two terms");
        };
        let mut tally = Tally::default();
        tally.add(1, oil, (Share::new(0.5), 2));
        tally.add(1, oil, (Share::ALL, 1));
        tally.add(1, oil, (Share::new(0.9), 3));
        tally.add(2, lamp, (Share::new(0.5), 1));
        let outlook = tally.outlook(&terms, 4, (Mean::default(), None), Share::ALL);
        assert_eq!((outlook.title, outlook.coverage.get()), (0.75, 0.5));
        assert_eq!(tally.latest(), 2);
    }
}
