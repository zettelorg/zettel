//! Going through all steps of a search.

use zettel_api::PageId;
use zettel_find::constants::{CANDIDATES, ROUNDS};
use zettel_find::{FoundBy, Judged, Step, Typing};
use zettel_index::{Broken, Candidate, Filters, Judges, Which, ranked};

use crate::finding::view;
use crate::support::{Sheet, asker, index};

/// Finds no page good enough, so that everything is looked at that there is.
struct Strict;

impl Judges for Strict {
    type Stop = Broken;

    fn prepare(&mut self, _: &[PageId]) -> Result<(), Broken> {
        Ok(())
    }

    fn judge(&mut self, _: &Step, _: Candidate) -> Option<(Judged, FoundBy)> {
        None
    }
}

/// Whoever is told that these are all of the pages must not find one more by another search.
#[test]
fn a_search_that_leaves_pages_out_does_not_call_the_others_all() {
    let most = u32::try_from(CANDIDATES * ROUNDS).unwrap();
    for (pages, is_all) in [(most, true), (most + 1, false)] {
        let sheets: Vec<Sheet> = (0..pages)
            .map(|number| Sheet::new(number, "Soup"))
            .collect();
        let view = view(&index(&sheets, 2));
        let (filters, asker) = (Filters::default(), asker(0));
        for which in [Which::First, Which::Later] {
            let mut search = view
                .search("soup", Typing::Finished, &filters, &asker)
                .unwrap();
            let ranked = ranked(&mut search, which, &mut Strict).unwrap();
            assert_eq!(ranked.is_all, is_all, "{pages} {which:?}");
        }
    }
}
