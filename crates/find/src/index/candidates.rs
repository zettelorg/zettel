//! Which rows to read, by the words they have.

use std::cmp::Reverse;

use zettel_text::Pattern;

use super::lexicon::Slot;
use super::row::Row;
use super::{TitleIndex, place};
use crate::constants::TITLES_SCORED;
use crate::evidence::Proof;
use crate::quality::{Likeness, quality};
use crate::score::{Outlook, Score, estimate};
use crate::share::Share;
use crate::tally::{Mean, Tally};
use crate::terms::{Alternative, Form, Term, Terms};
use crate::termset::TermSet;
use crate::title::has_form;

/// What is known of a row before its title is read.
#[derive(Debug, Clone, Copy, Default)]
struct Expected {
    /// The required terms that it has.
    terms: TermSet,
    /// Those of them that it certainly has.
    sure: TermSet,
    /// Those that the titles above it certainly have.
    above: TermSet,
    tally: Tally,
    is_excluded: bool,
}

impl Expected {
    /// A name of the row has something for a term, of so many words.
    fn answer(&mut self, at: usize, term: &Term, (proof, words): (Proof, usize)) {
        self.terms.insert(at);
        if proof.evidence().is_sure() {
            self.sure.insert(at);
        }
        self.tally.add(at + 1, term, (proof.share(), words));
    }
}

/// A row to read, with the terms that the titles above it have.
pub(super) type Candidate = (Slot, TermSet);

impl TitleIndex {
    /// The rows that have at least `least` of the required terms, one of them by themselves and the others at least by the
    /// titles above them, and nothing that is excluded. Of too many, those that are likely to score best.
    ///
    /// Whatever can rule a row out is looked at before that cut. Otherwise rows that are ruled out
    /// later could take the places of the ones that are meant.
    pub(super) fn candidates(&self, terms: &Terms, least: usize) -> Vec<Candidate> {
        let mut all = AllExpected(vec![Expected::default(); self.rows.len()]);
        let mut touched = Vec::new();
        let numbered = terms.terms.iter().enumerate();
        for (at, term) in numbered.filter(|(_, term)| term.is_required()) {
            self.answers(term, terms.likeness, |slot, (proof, words)| {
                all.change(slot, |row| {
                    if row.terms.is_empty() {
                        touched.push(slot);
                    }
                    row.answer(at, term, (proof, words));
                });
            });
        }
        for form in &terms.excluded {
            self.rows_with(form, |slot| {
                all.change(slot, |row| row.is_excluded = true);
            });
        }
        if terms.required().count() > 1 {
            for slot in &touched {
                let above = self.above(*slot, &all);
                all.change(*slot, |row| row.above = above);
            }
        }
        touched.retain(|slot| {
            let row = all.get(*slot);
            let has = usize::try_from(row.terms.with(row.above).len()).unwrap_or_default();
            has >= least && !row.is_excluded
        });
        if touched.len() > TITLES_SCORED {
            touched = self.likeliest(terms, &mut all, touched);
        }
        let with_above = touched.into_iter().map(|slot| (slot, all.get(slot).above));
        with_above.collect()
    }

    /// The terms that the titles above a row certainly have. "Budget" below "Kitchen" answers "kitchen budget".
    fn above(&self, slot: Slot, all: &AllExpected) -> TermSet {
        let up = |slot: Slot| self.slots.get(&self.row(slot)?.above?).copied();
        let mut found = TermSet::NONE;
        let mut way = vec![slot];
        while let Some(next) = way.last().copied().and_then(up)
            && !way.contains(&next)
        {
            found = found.with(all.get(next).sure);
            way.push(next);
        }
        found
    }

    /// The rows that are likely to score best, as far as can be told without reading them.
    fn likeliest(&self, terms: &Terms, all: &mut AllExpected, rows: Vec<Slot>) -> Vec<Slot> {
        // Optional terms find nothing, and only tell which rows are better.
        for (at, term) in terms.terms.iter().enumerate() {
            if !term.is_required() {
                let number = terms.terms.len() + at + 1;
                self.answers(term, terms.likeness, |slot, (proof, words)| {
                    let answer = (proof.share(), words);
                    all.change(slot, |row| row.tally.add(number, term, answer));
                });
            }
        }
        let ranked = rows.into_iter().filter_map(|slot| {
            let (row, expected) = (self.row(slot)?, all.get(slot));
            let words = row.called().map(|(_, named)| named.len()).min();
            let words = words.unwrap_or_default();
            let outlook = expected.outlook(terms, words);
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

    /// Passes on every row that answers the term, some more than once, with how well it does and by
    /// how many of its words.
    fn answers(
        &self,
        term: &Term,
        likeness: Likeness,
        mut offer: impl FnMut(Slot, (Proof, usize)),
    ) {
        if let Some(typed) = &term.typed {
            for (id, word) in self.lexicon.words() {
                if let Some(proof) = quality(&typed.text, word, typed.end, likeness) {
                    for slot in self.lexicon.rows(id) {
                        offer(*slot, (proof, 1));
                    }
                }
            }
        }
        for Alternative { form, proof } in &term.alternatives {
            let words = match form {
                Form::Word(_) | Form::Stem(_) | Form::Akin(_) => 1,
                Form::Initials(text) => text.chars().count(),
                Form::Phrase(phrase) => phrase.len(),
                Form::All(parts) => parts.len(),
            };
            self.rows_with(form, |slot| offer(slot, (*proof, words)));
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
            Form::Stem(_) | Form::Akin(_) => return,
            Form::Initials(text) => {
                self.rows_shortened(form, text, offer);
                return;
            }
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

impl TitleIndex {
    /// Passes on every row that has words with the first letters `text`, by a short look at each.
    fn rows_shortened(&self, form: &Form, text: &str, mut offer: impl FnMut(Slot)) {
        for (slot, row) in (0..).zip(&self.rows) {
            let called = row.iter().flat_map(Row::called);
            let mut called = called.filter(|(_, named)| named.may_be_short(text));
            if called.any(|(_, named)| named.read(&self.lexicon, |title| has_form(form, title))) {
                offer(slot);
            }
        }
    }
}

impl Expected {
    /// What is to be expected of a row whose shortest name has so many words.
    fn outlook(&self, terms: &Terms, words: usize) -> Outlook {
        let (mut above, mut present) = (Mean::default(), Mean::default());
        for (at, term) in terms.terms.iter().enumerate() {
            if self.terms.with(self.above).has(at) {
                present.add(Share::ALL.get(), term);
            }
            if self.above.has(at) {
                above.add(Share::ALL.get(), term);
            }
        }
        let present = present.of_required(terms);
        self.tally.outlook(terms, words, (above, None), present)
    }
}

/// A row by what is expected of it: the better comes first, and of equal ones the lower number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    score: Reverse<Score>,
    number: u32,
    slot: Slot,
}

/// One for each row.
struct AllExpected(Vec<Expected>);

impl AllExpected {
    fn get(&self, slot: Slot) -> Expected {
        let row = place(slot).and_then(|at| self.0.get(at));
        row.copied().unwrap_or_default()
    }

    fn change(&mut self, slot: Slot, change: impl FnOnce(&mut Expected)) {
        if let Some(row) = place(slot).and_then(|at| self.0.get_mut(at)) {
            change(row);
        }
    }
}
