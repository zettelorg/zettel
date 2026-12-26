//! Finding titles: candidates by their words, then the ranking that the server uses too.

use std::cmp::Reverse;
use std::collections::BTreeSet;

use zettel_text::Pattern;

use super::lexicon::{Slot, WordId};
use super::marks::marks;
use super::row::Row;
use super::{FoundBy, TitleHit, TitleIndex, place};
use crate::constants::{TITLES_FOUND, TITLES_SCORED};
use crate::quality::quality;
use crate::respell::{Respelled, respell};
use crate::score::{Score, Signals, Whole, estimate, score};
use crate::share::Share;
use crate::stage::Stage;
use crate::terms::{Alternative, Form, Term, Terms, Typing};
use crate::title::{answers, is_excluded, match_title};
use crate::understand::understand;

/// The rows found so far.
#[derive(Default)]
struct Found<'t> {
    /// Those of a step after those of the one before.
    hits: Vec<Hit>,
    rows: BTreeSet<Slot>,
    /// What the rows of each step were found with.
    terms: Vec<&'t Terms>,
}

struct Hit {
    place: Ranked,
    by: FoundBy,
    /// The place of its terms in [`Found::terms`].
    terms: usize,
}

/// A row by its place in the result: the better comes first, and of equal ones the lower number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    score: Reverse<Score>,
    number: u32,
    slot: Slot,
}

impl TitleIndex {
    /// The titles that `text` finds, the best first, at most [`TITLES_FOUND`]. The last word may be
    /// unfinished. Nothing in `text` is a pattern or a command, except quotes and a dash before a word.
    #[must_use]
    pub fn search(&self, text: &str) -> Vec<TitleHit> {
        let Some(typed) = understand(text, Typing::InProgress, self) else {
            return Vec::new();
        };
        let mut found = Found::default();
        self.run(Stage::Typed, &typed, &mut found);
        let as_typed = found.hits.len();
        let respelled = respell(typed.clone(), self);
        let terms = match &respelled {
            Respelled::Unchanged(terms) => terms,
            Respelled::Changed(terms) => {
                self.run(Stage::Respelled, terms, &mut found);
                terms
            }
        };
        if Stage::drops_one(terms, as_typed) {
            self.run(Stage::OneDropped, terms, &mut found);
        }
        if Stage::drops_two(terms, found.hits.len()) {
            self.run(Stage::TwoDropped, terms, &mut found);
        }
        self.best(found)
    }

    /// Adds what a step finds. A row that is there already keeps its score.
    fn run<'t>(&self, stage: Stage, terms: &'t Terms, found: &mut Found<'t>) {
        let whole = stage.whole(terms);
        for slot in self.candidates(terms, stage) {
            if found.rows.contains(&slot) {
                continue;
            }
            let Some(row) = self.row(slot).filter(|row| !self.is_excluded(row, terms)) else {
                continue;
            };
            if let Some((score, by)) = self.score(row, terms, stage, whole) {
                found.rows.insert(slot);
                found.hits.push(Hit {
                    place: Ranked {
                        score: Reverse(score),
                        number: row.number,
                        slot,
                    },
                    by,
                    terms: found.terms.len(),
                });
            }
        }
        found.terms.push(terms);
    }

    /// The score of a row by the best of all it is called, if one of them has enough of the terms.
    fn score(
        &self,
        row: &Row,
        terms: &Terms,
        stage: Stage,
        whole: Whole,
    ) -> Option<(Score, FoundBy)> {
        let scores = row.called().filter_map(|(by, named)| {
            let title = named.read(&self.lexicon, |title| match_title(terms, title));
            let has = title
                .per_term
                .iter()
                .filter(|share| !share.is_none())
                .count();
            let has_enough = has > 0 && has + stage.missing() >= terms.terms.len();
            has_enough.then(|| {
                let signals = Signals {
                    title,
                    body: None,
                    standing: row.standing(&self.personal),
                    whole,
                };
                (score(&signals, terms), by)
            })
        });
        // The first of equal ones, so the title before its other names.
        scores.reduce(|best, next| if next.0 > best.0 { next } else { best })
    }

    fn is_excluded(&self, row: &Row, terms: &Terms) -> bool {
        !terms.excluded.is_empty()
            && row
                .called()
                .any(|(_, named)| named.read(&self.lexicon, |title| is_excluded(terms, title)))
    }

    fn best(&self, mut found: Found<'_>) -> Vec<TitleHit> {
        found.hits.sort_unstable_by_key(|hit| hit.place);
        let best = found.hits.into_iter().take(TITLES_FOUND);
        let hits = best.filter_map(|Hit { place, by, terms }| {
            let terms = found.terms.get(terms)?;
            let (_, named) = self.row(place.slot)?.called().find(|named| named.0 == by)?;
            let marks = named.read(&self.lexicon, |title| {
                let places = answers(terms, title).into_iter().flatten();
                marks(&named.text, places.flat_map(|answer| answer.places))
            });
            Some(TitleHit {
                number: place.number,
                by,
                marks,
            })
        });
        hits.collect()
    }

    /// Rows that have enough of the terms, as far as their single words tell. If there are too many,
    /// those that are likely to score best.
    fn candidates(&self, terms: &Terms, stage: Stage) -> Vec<Slot> {
        let mut tally = vec![Tally::default(); self.rows.len()];
        let mut touched = Vec::new();
        for (at, term) in terms.terms.iter().enumerate() {
            self.words_for(term, |word, share| {
                for slot in self.lexicon.rows(word) {
                    let Some(tally) = place(*slot).and_then(|at| tally.get_mut(at)) else {
                        continue;
                    };
                    if tally.terms == 0 {
                        touched.push(*slot);
                    }
                    tally.add(at, share.get() * term.rarity.get());
                }
            });
        }
        let tally = |slot: Slot| {
            place(slot)
                .and_then(|at| tally.get(at))
                .copied()
                .unwrap_or_default()
        };
        let missing = |slot| terms.terms.len() - tally(slot).count();
        touched.retain(|slot| missing(*slot) <= stage.missing());
        if touched.len() > TITLES_SCORED {
            let all: f64 = terms.terms.iter().map(|term| term.rarity.get()).sum();
            let ranked = touched.iter().filter_map(|slot| {
                let (row, tally) = (self.row(*slot)?, tally(*slot));
                let words = row.called().map(|(_, named)| named.len()).min();
                let coverage = Share::of(tally.count(), words.unwrap_or_default());
                let score = estimate(Share::new(tally.sum / all), coverage, row.worth);
                Some(Ranked {
                    score: Reverse(score),
                    number: row.number,
                    slot: *slot,
                })
            });
            let mut ranked: Vec<Ranked> = ranked.collect();
            ranked.select_nth_unstable(TITLES_SCORED);
            ranked.truncate(TITLES_SCORED);
            touched = ranked.into_iter().map(|ranked| ranked.slot).collect();
        }
        touched
    }

    /// Passes on the words that can be part of an answer to the term, some more than once, each with
    /// how good an answer it can be part of.
    fn words_for(&self, term: &Term, mut offer: impl FnMut(WordId, Share)) {
        if let Some(typed) = &term.typed {
            for (id, word) in self.lexicon.words() {
                if let Some(share) = quality(&typed.text, word, typed.end) {
                    offer(id, share);
                }
            }
        }
        for Alternative { form, credit } in &term.alternatives {
            let words: Vec<&Pattern> = match form {
                Form::Word(word) => vec![word],
                Form::Stem(_) => Vec::new(),
                Form::Phrase(phrase) => phrase.iter().map(|word| &word.pattern).collect(),
                Form::All(parts) => parts.iter().collect(),
            };
            for word in words {
                for id in self.lexicon.matching(&word.text, word.end) {
                    offer(*id, *credit);
                }
            }
        }
    }
}

/// What is known of a row before its title is read.
#[derive(Clone, Copy, Default)]
struct Tally {
    /// One bit for each term it has. There are at most 16.
    terms: u16,
    /// How well it has them, times their rarity.
    sum: f64,
    /// The part of the latest term in that.
    latest: f64,
}

impl Tally {
    /// Counts an answer to the term at `at`. Only the best to each counts. All answers to one term come
    /// before those to the next.
    fn add(&mut self, at: usize, answer: f64) {
        let bit = 1 << at;
        if self.terms & bit == 0 {
            self.terms |= bit;
            self.latest = 0.0;
        }
        if answer > self.latest {
            self.sum += answer - self.latest;
            self.latest = answer;
        }
    }

    fn count(self) -> usize {
        usize::try_from(self.terms.count_ones()).unwrap_or_default()
    }
}
