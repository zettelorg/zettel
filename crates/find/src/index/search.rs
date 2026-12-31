//! Finding titles.

use super::candidates::Candidate;
use super::marks::marks;
use super::row::Row;
use super::{Numbered, TitleHit, TitleIndex};
use crate::constants::TITLES_FOUND;
use crate::found::{Found, FoundBy, best_name};
use crate::stage::Stage;
use crate::steps::{Judged, Step, Steps};
use crate::terms::{Alternative, Typing};
use crate::termset::TermSet;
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
        while let Some(step) = steps.next(found.sure(), self) {
            self.run(step, &mut found);
        }
        self.best(&found)
    }

    /// Adds what a step finds.
    fn run(&self, step: Step, found: &mut Found<Numbered>) {
        found.begin(step.clone());
        let mut offer = |(slot, above): Candidate| {
            let Some(row) = self.row(slot) else {
                return;
            };
            let key = Numbered {
                number: row.number,
                slot,
            };
            if found.wants(key)
                && let Some((judged, by)) = self.score((row, above), &step)
            {
                found.add(key, judged, by);
            }
        };
        match step.stage {
            Stage::Title | Stage::InTitle => {
                let forms = step.terms.terms.iter().flat_map(|term| &term.alternatives);
                for Alternative { form, .. } in forms {
                    self.rows_with(form, |slot| offer((slot, TermSet::NONE)));
                }
            }
            Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::Respelled
            | Stage::SomeMissing => {
                let rows = self.candidates(&step.terms, step.least());
                rows.into_iter().for_each(offer);
            }
        }
    }

    /// The score of a row by the best of all it is called.
    fn score(&self, (row, above): (&Row, TermSet), step: &Step) -> Option<(Judged, FoundBy)> {
        let standing = row.standing(&self.personal);
        let scores = row.called().filter_map(|(by, named)| {
            let judge = |title: Title<'_>| step.judge(&named.text, title, (None, above), standing);
            Some((named.read(&self.lexicon, judge)?, by))
        });
        best_name(scores)
    }

    fn best(&self, found: &Found<Numbered>) -> Vec<TitleHit> {
        let hits = found.best(TITLES_FOUND, |_| true);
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
                whole: hit.whole,
            })
        });
        hits.collect()
    }
}
