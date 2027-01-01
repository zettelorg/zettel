//! Going through the steps of a search, for the best pages first. There is one way to do that, for the server and for
//! whoever measures how good it is.

use zettel_api::PageId;
use zettel_find::constants::{FULL, ROUNDS};
use zettel_find::{Found, FoundBy, Judged, Stage, Step, TermSet, Terms};

use crate::broken::Broken;
use crate::matches::Candidate;
use crate::search::Search;

/// Whoever knows the pages as they are now. The index does not know their titles, and can be behind.
pub trait Judges {
    /// Why it goes no further.
    type Stop: From<Broken>;

    /// These are asked about next.
    fn prepare(&mut self, pages: &[PageId]) -> Result<(), Self::Stop>;

    /// What a page is to a step, by the best of its names. `None` if it is no result.
    fn judge(&mut self, step: &Step, candidate: Candidate) -> Option<(Judged, FoundBy)>;
}

/// Which part of the results is asked for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Which {
    First,
    /// Those that were found so far may all belong before it.
    Later,
}

/// What a search has found.
#[derive(Debug)]
pub struct Ranked {
    pub found: Found<PageId>,
    /// Whether every page that a step finds was looked at.
    pub is_all: bool,
    /// The words as they were read, and those that no page has as they were typed.
    pub unanswered: Option<(Terms, TermSet)>,
}

/// The pages that a search finds.
pub fn ranked<J: Judges>(
    search: &mut Search<'_>,
    which: Which,
    judges: &mut J,
) -> Result<Ranked, J::Stop> {
    let mut ranked = Ranked {
        found: Found::default(),
        is_all: true,
        unanswered: None,
    };
    // Whoever goes on may come to those that lack something.
    let most = match which {
        Which::First => usize::MAX,
        Which::Later => FULL,
    };
    while let Some(step) = search.next(ranked.found.sure().min(most))? {
        ranked.take_step((search, which), &step, judges)?;
    }
    Ok(ranked)
}

impl Ranked {
    fn take_step<J: Judges>(
        &mut self,
        (search, which): (&Search<'_>, Which),
        step: &Step,
        judges: &mut J,
    ) -> Result<(), J::Stop> {
        let mut matches = search.find(step)?;
        self.found.begin(step.clone());
        if step.stage == Stage::Typed {
            self.unanswered = Some((step.terms.clone(), matches.unanswered()));
        }
        for round in 1..=ROUNDS {
            let candidates = matches.next_candidates()?.into_iter();
            let candidates: Vec<_> = candidates.filter(|it| self.found.wants(it.page)).collect();
            let pages: Vec<PageId> = candidates.iter().map(|it| it.page).collect();
            judges.prepare(&pages)?;
            for candidate in candidates {
                let page = candidate.page;
                if let Some((judged, by)) = judges.judge(step, candidate) {
                    self.found.add(page, judged, by);
                }
            }
            // The next candidates of a step cannot matter any more.
            let has_enough = which == Which::First
                && round >= step.stage.least_rounds()
                && self.found.len() > FULL;
            if has_enough || !matches.has_more() {
                break;
            }
        }
        self.is_all &= !matches.has_more() && !matches.is_cut();
        Ok(())
    }
}
