//! Searching for a text, step by step.

use zettel_find::{Stage, Step, Steps, Typing};

use crate::answers::Answers;
use crate::broken::{Broken, reading};
use crate::dated::{Dated, Order, dated};
use crate::matches::Matches;
use crate::view::ReadableView;
use crate::wanted::{Asker, Filters, LookIn, Within};

/// One search.
///
/// ```ignore
/// let mut search = view.search(text, typing, &filters, &asker)?;
/// while let Some(step) = search.next(found.len())? {
///     let mut matches = search.find(&step)?;
///     found.begin(step.clone());
///     // Ask the database about each candidate, give what it knows to `step.judge`, and the score to
///     // `found.add`. If too few are left, take the next ones.
///     let candidates = matches.next_candidates()?;
/// }
/// ```
#[derive(Debug)]
pub struct Search<'v> {
    pub(crate) view: &'v ReadableView,
    /// One for each segment.
    pub(crate) within: Vec<Within>,
    look_in: LookIn,
    steps: Steps,
}

impl ReadableView {
    /// Reads a text as a query, for the pages that `filters` let through.
    pub fn search(
        &self,
        text: &str,
        typing: Typing,
        filters: &Filters,
        asker: &Asker,
    ) -> Result<Search<'_>, Broken> {
        let within = self.within(filters, asker)?;
        let steps = Steps::new(text, typing, self);
        self.check()?;
        Ok(Search {
            view: self,
            within,
            look_in: filters.look_in,
            steps,
        })
    }

    /// The first `most` pages after `after` that `filters` let through, by date.
    pub fn by_date(
        &self,
        filters: &Filters,
        asker: &Asker,
        order: Order,
        after: Option<Dated>,
        most: usize,
    ) -> Result<Vec<Dated>, Broken> {
        let within = self.within(filters, asker)?;
        let docs = within.iter().map(|within| &within.docs);
        reading(|| Ok(dated(self.segments.iter().zip(docs), order, after, most)))
    }

    fn within(&self, filters: &Filters, asker: &Asker) -> Result<Vec<Within>, Broken> {
        let within = |segment| Within::new(segment, &self.fields, filters, asker);
        reading(|| self.segments.iter().map(within).collect())
    }
}

impl Search<'_> {
    /// The next step that is needed, if `found` pages are left of those that were found so far.
    pub fn next(&mut self, found: usize) -> Result<Option<Step>, Broken> {
        let step = self.steps.next(found, self.view);
        // A step that was made of wrong counts is none.
        self.view.check()?;
        Ok(step)
    }

    /// What the query was understood as.
    #[must_use]
    pub fn steps(&self) -> &Steps {
        &self.steps
    }

    /// The pages that a step finds, those that are likely to score best first.
    pub fn find(&self, step: &Step) -> Result<Matches<'_>, Broken> {
        reading(|| Matches::new(self, self.answers(step)?, step))
    }

    /// The first `most` pages after `after` that a step finds, by date. Whether a page is a result, only
    /// [`Step::judge`] can say.
    pub fn find_by_date(
        &self,
        step: &Step,
        order: Order,
        after: Option<Dated>,
        most: usize,
    ) -> Result<Vec<Dated>, Broken> {
        reading(|| {
            let answers = self.answers(step)?;
            let docs = answers.iter().map(|answers| &answers.docs);
            Ok(dated(
                self.view.segments.iter().zip(docs),
                order,
                after,
                most,
            ))
        })
    }

    fn answers(&self, step: &Step) -> tantivy::Result<Vec<Answers>> {
        let look_in = match step.stage {
            Stage::Title | Stage::InTitle => LookIn::Titles,
            Stage::Typed
            | Stage::InParts
            | Stage::Inside
            | Stage::Respelled
            | Stage::OneDropped
            | Stage::TwoDropped
            | Stage::Rarest => self.look_in,
        };
        let segments = self.view.segments.iter().zip(&self.within);
        segments
            .map(|(segment, within)| Answers::new(self.view, segment, &within.docs, step, look_in))
            .collect()
    }
}
