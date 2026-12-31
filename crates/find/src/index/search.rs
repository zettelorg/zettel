//! Finding titles.

use std::collections::{BTreeMap, BTreeSet};

use super::lexicon::Slot;
use super::marks::marks;
use super::row::Row;
use super::{Numbered, TitleHit, TitleIndex};
use crate::constants::{PAGES_ABOVE, TITLES_FOUND};
use crate::found::{Found, FoundBy, Hit, best_name};
use crate::score::Score;
use crate::stage::Stage;
use crate::steps::{Step, Steps};
use crate::terms::{Alternative, Terms, Typing};
use crate::title::{Title, answers};

impl TitleIndex {
    /// The titles that `text` finds, the best first, at most [`TITLES_FOUND`]. The last word may be
    /// unfinished.
    ///
    /// The text is a title before it is a query: the page that is called just that comes first, even
    /// if a dash or a quote in it would mean something else. Nothing in it is ever a pattern.
    #[must_use]
    pub fn search(&self, text: &str) -> Vec<TitleHit> {
        let mut found = Found::default();
        let mut steps = Steps::new(text, Typing::InProgress, self);
        while let Some(step) = steps.next(found.len(), self) {
            self.run(step, &mut found);
        }
        self.best(&found)
    }

    /// Adds what a step finds.
    fn run(&self, step: Step, found: &mut Found<Numbered>) {
        found.begin(step.clone());
        let mut offer = |slot| {
            let Some(row) = self.row(slot) else {
                return;
            };
            let key = Numbered {
                number: row.number,
                slot,
            };
            if found.wants(key)
                && let Some((score, by)) = self.score(row, &step)
            {
                found.add(key, score, by);
            }
        };
        match step.stage {
            Stage::Title | Stage::InTitle => {
                let forms = step.terms.terms.iter().flat_map(|term| &term.alternatives);
                for Alternative { form, .. } in forms {
                    self.rows_with(form, &mut offer);
                }
            }
            Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::Respelled
            | Stage::OneDropped
            | Stage::TwoDropped
            | Stage::Rarest => {
                let rows = self.candidates(&step.terms, step.least());
                rows.into_iter().for_each(offer);
            }
        }
    }

    /// The score of a row by the best of all it is called.
    fn score(&self, row: &Row, step: &Step) -> Option<(Score, FoundBy)> {
        let standing = row.standing(&self.personal);
        let scores = row.called().filter_map(|(by, named)| {
            let judge = |title: Title<'_>| step.judge(&named.text, title, None, standing);
            Some((named.read(&self.lexicon, judge)?, by))
        });
        best_name(scores)
    }

    fn best(&self, found: &Found<Numbered>) -> Vec<TitleHit> {
        // For each step, the rows that have each of its required terms: made when two rows are equal.
        let mut having: BTreeMap<usize, Vec<BTreeSet<Slot>>> = BTreeMap::new();
        let above = |hit: &Hit<Numbered>, number: usize, step: &Step| {
            let having = having
                .entry(number)
                .or_insert_with(|| self.rows_having(&step.terms));
            self.above_have(hit.key.slot, having)
        };
        let hits = found.best_by(TITLES_FOUND, |_| true, above);
        let hits = hits.filter_map(|(hit, step)| {
            let (_, named) = self
                .row(hit.key.slot)?
                .called()
                .find(|named| named.0 == hit.by)?;
            let marks = named.read(&self.lexicon, |title| {
                let places = answers(&step.terms, title).into_iter().flatten();
                marks(&named.text, places.flat_map(|answer| answer.places))
            });
            Some(TitleHit {
                number: hit.key.number,
                by: hit.by,
                marks,
                certainty: hit.certainty,
                whole: step.stage.whole(&step.terms),
            })
        });
        hits.collect()
    }

    /// For each required term, the rows that are called something with it.
    fn rows_having(&self, terms: &Terms) -> Vec<BTreeSet<Slot>> {
        let rows = terms.required().map(|term| {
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
