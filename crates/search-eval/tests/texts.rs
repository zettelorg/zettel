//! The quality gate of the search in texts.

use zettel_index::Filters;
use zettel_search_eval::corpus::Corpus;
use zettel_search_eval::data::{independent_queries, queries};
use zettel_search_eval::judge::{Outcome, judge};
use zettel_search_eval::texts::{SHOWN, in_memory, lists_of_ana};
use zettel_search_eval::titles::all;

/// Pages of all workspaces, of which Ana reads 14,231.
const PAGES: u32 = 20_000;
/// How many queries of 100 have to find their page among the first 1, 3 and 10: our own ones, and those
/// by somebody who did not know the rules. Raise them when search gets better; never lower one.
const WANTED: [[f64; 3]; 2] = [[91.0, 93.0, 96.0], [71.0, 83.0, 91.0]];

/// How many queries of 100 found their page among the first 1, 3 and 10.
fn percent(outcome: &Outcome) -> [f64; 3] {
    let words = &outcome.report.words;
    let percent = |found: u32| f64::from(found) * 100.0 / f64::from(words.queries);
    [words.top1, words.top3, words.top10].map(percent)
}

#[test]
fn texts_are_found_and_no_hidden_one_is() {
    let corpus = Corpus::new(1, PAGES).unwrap();
    let (index, known) = in_memory(all(&corpus)).unwrap();
    let (filters, ana) = (Filters::default(), known.ana());
    let search = |text: &str| -> Vec<u32> {
        let view = index.view(&lists_of_ana(), known.people()).unwrap();
        let rows = known.search(&view, (&filters, &ana), text, SHOWN).unwrap();
        rows.into_iter().map(|row| row.number).collect()
    };
    let own = judge(&queries().unwrap(), &corpus, search);
    let independent = judge(&independent_queries().unwrap(), &corpus, search);
    assert!(own.leaks.is_empty() && independent.leaks.is_empty());
    for (outcome, wanted) in [&own, &independent].into_iter().zip(WANTED) {
        let found = percent(outcome);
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
}
