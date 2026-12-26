//! Which rows to read, by the words they have.

use std::cmp::Reverse;

use zettel_text::Pattern;

use super::lexicon::Slot;
use super::{TitleIndex, place};
use crate::constants::TITLES_SCORED;
use crate::quality::{Likeness, quality};
use crate::score::{Outlook, Score, estimate};
use crate::share::Share;
use crate::terms::{Alternative, Form, Term, Terms};
use crate::title::has_form;

/// What is known of a row before its title is read.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    /// How many required terms it has.
    terms: usize,
    /// How well it has them, times their weight.
    sum: f64,
    /// How many of its words answer a term.
    words: usize,
    /// The latest term it has, counted from 1, and its part in the two numbers above.
    latest: (usize, f64, usize),
    is_excluded: bool,
}

/// Something in a title that answers a term.
#[derive(Debug, Clone, Copy)]
struct Answer {
    share: Share,
    /// How many words it is made of.
    words: usize,
}

impl TitleIndex {
    /// The rows that have at least `least` of the required terms and nothing that is excluded. Of too
    /// many, those that are likely to score best.
    ///
    /// Whatever can rule a row out is looked at before that cut. Otherwise rows that are ruled out
    /// later could take the places of the ones that are meant.
    pub(super) fn candidates(&self, terms: &Terms, least: usize) -> Vec<Slot> {
        let mut tallies = Tallies(vec![Tally::default(); self.rows.len()]);
        let mut touched = Vec::new();
        let required = terms.terms.iter().filter(|term| term.is_required());
        for (number, term) in (1..).zip(required) {
            self.answers(term, terms.likeness, |slot, answer| {
                tallies.change(slot, |tally| {
                    if tally.terms == 0 {
                        touched.push(slot);
                    }
                    tally.terms += usize::from(tally.latest.0 != number);
                    tally.add(number, answer, term.weight());
                });
            });
        }
        for form in &terms.excluded {
            self.rows_with(form, |slot| {
                tallies.change(slot, |tally| tally.is_excluded = true);
            });
        }
        touched.retain(|slot| {
            let tally = tallies.get(*slot);
            tally.terms >= least && !tally.is_excluded
        });
        if touched.len() > TITLES_SCORED {
            self.likeliest(terms, tallies, touched)
        } else {
            touched
        }
    }

    /// The rows that are likely to score best, as far as can be told without reading them.
    fn likeliest(&self, terms: &Terms, mut tallies: Tallies, rows: Vec<Slot>) -> Vec<Slot> {
        // Optional terms find nothing, and only tell which rows are better.
        let optional = terms.terms.iter().filter(|term| !term.is_required());
        for (number, term) in (terms.terms.len() + 1..).zip(optional) {
            self.answers(term, terms.likeness, |slot, answer| {
                tallies.change(slot, |tally| tally.add(number, answer, term.weight()));
            });
        }
        let all: f64 = terms.terms.iter().map(Term::weight).sum();
        let ranked = rows.into_iter().filter_map(|slot| {
            let (row, tally) = (self.row(slot)?, tallies.get(slot));
            let words = row.called().map(|(_, named)| named.len()).min();
            let words = words.unwrap_or_default().max(terms.terms.len());
            let coverage = Share::of(tally.words, words);
            let outlook = Outlook {
                title: Share::new(tally.sum / all).get(),
                coverage,
                body: None,
                present: Share::ALL,
            };
            let score = estimate(&outlook, row.worth);
            Some(Ranked {
                score: Reverse(score),
                number: row.number,
                slot,
            })
        });
        let mut ranked: Vec<Ranked> = ranked.collect();
        if ranked.len() > TITLES_SCORED {
            ranked.select_nth_unstable(TITLES_SCORED);
            ranked.truncate(TITLES_SCORED);
        }
        ranked.into_iter().map(|ranked| ranked.slot).collect()
    }

    /// Passes on every row that answers the term, some more than once, with how well it does.
    fn answers(&self, term: &Term, likeness: Likeness, mut offer: impl FnMut(Slot, Answer)) {
        if let Some(typed) = &term.typed {
            for (id, word) in self.lexicon.words() {
                if let Some(share) = quality(&typed.text, word, typed.end, likeness) {
                    for slot in self.lexicon.rows(id) {
                        offer(*slot, Answer { share, words: 1 });
                    }
                }
            }
        }
        for Alternative { form, credit } in &term.alternatives {
            let words = match form {
                Form::Word(_) | Form::Stem(_) => 1,
                Form::Phrase(phrase) => phrase.len(),
                Form::All(parts) => parts.len(),
            };
            let answer = Answer {
                share: *credit,
                words,
            };
            self.rows_with(form, |slot| offer(slot, answer));
        }
    }

    /// Passes on every row that has `form`, some more than once. For words that have to be together
    /// only the rows with the rarest of them are read.
    pub(super) fn rows_with(&self, form: &Form, mut offer: impl FnMut(Slot)) {
        let ids = |word: &Pattern| self.lexicon.matching(&word.text, word.end);
        let slots = |word: &Pattern| ids(word).iter().flat_map(|id| self.lexicon.rows(*id));
        let patterns: Vec<&Pattern> = match form {
            Form::Word(word) => {
                slots(word).for_each(|slot| offer(*slot));
                return;
            }
            Form::Stem(_) => return,
            Form::Phrase(phrase) => phrase.iter().map(|word| &word.pattern).collect(),
            Form::All(parts) => parts.iter().collect(),
        };
        let count = |word: &&&Pattern| self.lexicon.count(ids(word).iter().copied());
        let Some(rarest) = patterns.iter().min_by_key(count) else {
            return;
        };
        for slot in slots(rarest) {
            let mut called = self.row(*slot).into_iter().flat_map(|row| row.called());
            if called.any(|(_, named)| named.read(&self.lexicon, |title| has_form(form, title))) {
                offer(*slot);
            }
        }
    }
}

/// A row by what is expected of it: the better comes first, and of equal ones the lower number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    score: Reverse<Score>,
    number: u32,
    slot: Slot,
}

/// A tally for each row.
struct Tallies(Vec<Tally>);

impl Tallies {
    fn get(&self, slot: Slot) -> Tally {
        let tally = place(slot).and_then(|at| self.0.get(at));
        tally.copied().unwrap_or_default()
    }

    fn change(&mut self, slot: Slot, change: impl FnOnce(&mut Tally)) {
        if let Some(tally) = place(slot).and_then(|at| self.0.get_mut(at)) {
            change(tally);
        }
    }
}

impl Tally {
    /// Counts an answer to the term `number`. Only the best to each counts. All answers to one term
    /// come before those to the next.
    fn add(&mut self, number: usize, answer: Answer, weight: f64) {
        if self.latest.0 != number {
            self.latest = (number, 0.0, 0);
        }
        let (_, share, words) = self.latest;
        if answer.share.get() > share {
            self.sum += (answer.share.get() - share) * weight;
            self.words = self.words + answer.words - words;
            self.latest = (number, answer.share.get(), answer.words);
        }
    }
}
