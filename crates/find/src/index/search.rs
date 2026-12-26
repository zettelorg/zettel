//! Finding titles: first the text as a title, then as a query, step by step.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use zettel_text::{Need, Pattern, PhraseWord, TitleWord, WordEnd, title_words};

use super::found::{Found, Hit, Ranked};
use super::lexicon::Slot;
use super::marks::marks;
use super::row::{Named, Row};
use super::{FoundBy, TitleHit, TitleIndex};
use crate::constants::{LEAST_RARITY, PAGES_ABOVE, TITLES_FOUND};
use crate::respell::{Respelled, respell};
use crate::score::{Score, Signals, Whole, score};
use crate::share::Share;
use crate::stage::Stage;
use crate::terms::{Alternative, Form, Rarity, Reading, Term, Terms, Typing};
use crate::title::{answers, match_title};
use crate::understand::{understand, understand_in_parts};

impl TitleIndex {
    /// The titles that `text` finds, the best first, at most [`TITLES_FOUND`]. The last word may be
    /// unfinished.
    ///
    /// The text is a title before it is a query: the page that is called just that comes first, even
    /// if a dash or a quote in it would mean something else. Nothing in it is ever a pattern.
    #[must_use]
    pub fn search(&self, text: &str) -> Vec<TitleHit> {
        let mut found = Found::default();
        let typed = understand(text, Typing::InProgress, self);
        let is_literal = typed
            .as_ref()
            .is_none_or(|terms| !terms.excluded.is_empty());
        self.find_title(text, is_literal, &mut found);
        if let Some(typed) = typed {
            self.find(text, typed, &mut found);
        }
        self.best(found)
    }

    /// Finds the pages whose title is `text`. If the query language would leave something of it out
    /// (`is_literal`), it also finds titles that go on, and all of them have to be written that way.
    fn find_title(&self, text: &str, is_literal: bool, found: &mut Found) {
        let written = as_written(text);
        let is_same = |named: &Named| !is_literal || as_written(&named.text).contains(&written);
        self.find_words(text, WordEnd::Whole, found, |named, words| {
            (named.len() == words && is_same(named)).then_some(Whole::Title)
        });
        if is_literal {
            self.find_words(text, WordEnd::Open, found, |named, _| {
                is_same(named).then_some(Whole::AsTyped)
            });
        }
    }

    /// Finds titles that have all words of `text` in sequence, if `whole`, given the title and the
    /// number of these words, says how much of the text that answers.
    fn find_words(
        &self,
        text: &str,
        end: WordEnd,
        found: &mut Found,
        whole: impl Fn(&Named, usize) -> Option<Whole>,
    ) {
        let Some((terms, words)) = in_sequence(text, end) else {
            return;
        };
        found.with(terms.clone());
        for Alternative { form, .. } in terms.terms.iter().flat_map(|term| &term.alternatives) {
            self.rows_with(form, |slot| {
                let row = self.row(slot);
                let score = |row| self.score(row, &terms, 1, |named| whole(named, words));
                if let Some((row, (score, by))) = row.and_then(|row| Some((row, score(row)?))) {
                    found.add(ranked(row, slot, score), by);
                }
            });
        }
    }

    /// Finds what the query asks for, and more the less it finds.
    fn find(&self, text: &str, typed: Terms, found: &mut Found) {
        let mut terms = typed;
        self.run(Stage::Typed, &terms, found);
        if Stage::InParts.is_needed(&terms, found.len())
            && let Some(parts) = understand_in_parts(text, Typing::InProgress, self)
        {
            terms = parts;
            self.run(Stage::InParts, &terms, found);
        }
        let as_typed = found.len();
        let terms = match respell(terms, self) {
            Respelled::Unchanged(terms) => terms,
            Respelled::Changed(terms) => {
                self.run(Stage::Respelled, &terms, found);
                terms
            }
        };
        if Stage::OneDropped.is_needed(&terms, as_typed) {
            self.run(Stage::OneDropped, &terms, found);
        }
        if Stage::TwoDropped.is_needed(&terms, found.len()) {
            self.run(Stage::TwoDropped, &terms, found);
        }
    }

    /// Adds what a step finds. A row of an earlier step keeps its score, but the text as a title is no
    /// step: a row that both readings find has the better of the two.
    fn run(&self, stage: Stage, terms: &Terms, found: &mut Found) {
        let whole = stage.whole(terms);
        let least = terms.required().count().saturating_sub(stage.missing());
        found.with(terms.clone());
        for slot in self.candidates(terms, stage) {
            if stage != Stage::Typed && found.has(slot) {
                continue;
            }
            let Some(row) = self.row(slot) else {
                continue;
            };
            if let Some((score, by)) = self.score(row, terms, least, |_| Some(whole)) {
                found.add(ranked(row, slot, score), by);
            }
        }
    }

    /// The score of a row by the best of all it is called, among those that have at least `least` of the
    /// required terms and for which `whole` says how much of the text they answer.
    fn score(
        &self,
        row: &Row,
        terms: &Terms,
        least: usize,
        whole: impl Fn(&Named) -> Option<Whole>,
    ) -> Option<(Score, FoundBy)> {
        let scores = row.called().filter_map(|(by, named)| {
            let whole = whole(named)?;
            let title = named.read(&self.lexicon, |title| match_title(terms, title));
            let shares = terms.terms.iter().zip(&title.per_term);
            let has = shares.filter(|(term, share)| term.is_required() && !share.is_none());
            (has.count() >= least.max(1)).then(|| {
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

    fn best(&self, found: Found) -> Vec<TitleHit> {
        // For each step, the rows that have each of its required terms: made when two rows are equal.
        let mut having: BTreeMap<usize, Vec<BTreeSet<Slot>>> = BTreeMap::new();
        let above = |slot: Slot, step: usize, terms: &Terms| {
            let having = having
                .entry(step)
                .or_insert_with(|| self.rows_having(terms));
            self.above_have(slot, having)
        };
        let hits = found
            .best(TITLES_FOUND, above)
            .filter_map(|(Hit { place, by, .. }, terms)| {
                let (_, named) = self.row(place.slot)?.called().find(|named| named.0 == by)?;
                let marks = named.read(&self.lexicon, |title| {
                    let places = answers(&terms, title).into_iter().flatten();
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

    /// For each required term, the rows that are called something with it.
    fn rows_having(&self, terms: &Terms) -> Vec<BTreeSet<Slot>> {
        let required = terms.terms.iter().filter(|term| term.is_required());
        let rows = required.map(|term| {
            let mut rows = BTreeSet::new();
            for Alternative { form, .. } in &term.alternatives {
                self.rows_with(form, |slot| {
                    rows.insert(slot);
                });
            }
            rows
        });
        rows.collect()
    }

    /// How many of the terms the pages above a row have between them. "Meeting notes" below
    /// "Website" has one more of "website meeting" than "Meeting notes" below "Kitchen".
    fn above_have(&self, slot: Slot, having: &[BTreeSet<Slot>]) -> u32 {
        let mut found: BTreeSet<usize> = BTreeSet::new();
        let mut above = self.row(slot).and_then(|row| row.above);
        for _ in 0..PAGES_ABOVE {
            let Some(slot) = above.and_then(|number| self.slots.get(&number)) else {
                break;
            };
            let has = having
                .iter()
                .enumerate()
                .filter(|(_, rows)| rows.contains(slot));
            found.extend(has.map(|(term, _)| term));
            above = self.row(*slot).and_then(|row| row.above);
        }
        u32::try_from(found.len()).unwrap_or(u32::MAX)
    }
}

fn ranked(row: &Row, slot: Slot, score: Score) -> Ranked {
    Ranked {
        score: Reverse(score),
        number: row.number,
        slot,
    }
}

/// The text as one term, all its words in sequence, and how many they are. `None` if it has none.
fn in_sequence(text: &str, end: WordEnd) -> Option<(Terms, usize)> {
    let words = title_words(text).words;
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
            credit: Share::ALL,
        }],
        need: Need::Required,
        pages: 0,
        rarity: Rarity::new(0, 0).at_least(LEAST_RARITY),
    };
    let terms = Terms {
        terms: vec![term],
        excluded: Vec::new(),
        reading: Reading::AsTyped,
    };
    Some((terms, words.len()))
}

/// A text as it was typed, apart from case and the width of its spaces.
fn as_written(text: &str) -> String {
    let words: Vec<&str> = text.split_whitespace().collect();
    let words = words.join(" ");
    words.chars().flat_map(char::to_lowercase).collect()
}
