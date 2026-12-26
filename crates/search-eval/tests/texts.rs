//! The quality gate of the search in texts.

use anyhow::Result;
use zettel_index::Filters;
use zettel_search_eval::corpus::Corpus;
use zettel_search_eval::data::{Query, independent_queries, notes_queries, queries};
use zettel_search_eval::judge::{Outcome, judge};
use zettel_search_eval::texts::{SHOWN, in_memory, lists_of_ana};
use zettel_search_eval::titles::all;

/// Pages of all workspaces, of which Ana reads 14,231.
const PAGES: u32 = 20_000;

/// Asks some queries, and fails if fewer than `wanted` of 100 find their page among the first 1, 3 and
/// 10. Raise a number when search gets better; never lower one.
fn gate(corpus: &Corpus, sets: Vec<(Vec<Query>, [f64; 3])>) -> Result<()> {
    let (index, known) = in_memory(all(corpus))?;
    let (filters, ana) = (Filters::default(), known.ana());
    for (queries, wanted) in sets {
        let mut failed = None;
        let outcome = judge(&queries, corpus, |text| {
            let rows = index
                .view(&lists_of_ana(), known.people())
                .map_err(anyhow::Error::from)
                .and_then(|view| known.search(&view, (&filters, &ana), text, SHOWN));
            let rows = rows.unwrap_or_else(|error| {
                failed = Some(error);
                Vec::new()
            });
            rows.into_iter().map(|row| row.number).collect()
        });
        failed.map_or(Ok(()), Err)?;
        assert!(outcome.leaks.is_empty(), "{:?}", outcome.leaks);
        let found = percent(&outcome);
        println!("{found:.1?} of {}", outcome.report.words.queries);
        assert!(
            found
                .iter()
                .zip(&wanted)
                .all(|(found, wanted)| found >= wanted),
            "only {found:.1?} instead of {wanted:.1?}, not found: {:#?}",
            outcome.misses
        );
    }
    Ok(())
}

fn percent(outcome: &Outcome) -> [f64; 3] {
    let words = &outcome.report.words;
    let percent = |found: u32| f64::from(found) * 100.0 / f64::from(words.queries);
    [words.top1, words.top3, words.top10].map(percent)
}

/// Our own queries, and those by somebody who did not know the rules.
#[test]
fn texts_are_found_and_no_hidden_one_is() {
    let corpus = Corpus::new(1, PAGES).unwrap();
    let own = (queries().unwrap(), [91.0, 93.0, 96.0]);
    let independent = (independent_queries().unwrap(), [74.0, 84.0, 91.0]);
    gate(&corpus, vec![own, independent]).unwrap();
}

#[test]
fn a_family_finds_its_notes() {
    let corpus = Corpus::new(1, PAGES).unwrap().with_notes().unwrap();
    let notes = (notes_queries().unwrap(), [93.0, 95.0, 97.0]);
    gate(&corpus, vec![notes]).unwrap();
}
