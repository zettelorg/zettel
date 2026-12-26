//! The quality gate of the title search.

use zettel_search_eval::corpus::Corpus;
use zettel_search_eval::judge::{Outcome, judge};
use zettel_search_eval::score::Tally;
use zettel_search_eval::titles::{expected_hits, independent_queries, index, queries, readable};

/// Pages of all workspaces, of which Ana reads 14,231. The example `titles` measures larger ones, which
/// take too long to make in a debug build. The same floor holds at 125,000.
const PAGES: u32 = 20_000;
/// How many of the 66 queries have to find their page among the first three. Raise it when search
/// gets better; never lower it.
const WANTED: u32 = 60;

fn line(what: &str, tally: &Tally) -> String {
    let Tally {
        queries,
        top1,
        top3,
        top10,
    } = tally;
    format!("{what}: {top1} / {top3} / {top10} of {queries} in the first 1 / 3 / 10")
}

#[test]
fn titles_are_found_and_no_hidden_one_is() {
    let corpus = Corpus::new(1, PAGES).unwrap();
    let pages: Vec<_> = readable(&corpus).collect();
    let index = index(&pages);
    let search = |text: &str| -> Vec<u32> {
        index
            .search(text)
            .into_iter()
            .map(|hit| hit.number)
            .collect()
    };
    let own = judge(&queries().unwrap(), &corpus, search);
    let independent = judge(&independent_queries().unwrap(), &corpus, search);
    let tally = |outcome: &Outcome| outcome.report.words.clone();
    println!(
        "{} titles\n{}\n{}",
        pages.len(),
        line("own", &tally(&own)),
        line("independent", &tally(&independent))
    );
    assert!(own.leaks.is_empty() && independent.leaks.is_empty());
    let found = tally(&own);
    assert_eq!(found.queries, 66);
    assert!(
        found.top3 >= WANTED,
        "{}, not found: {:?}",
        line("own", &found),
        own.misses
    );
}

/// `web/tooling/find.test.ts` finds the same with the file that the browser gets.
#[test]
fn the_expected_hits_are_what_is_found() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/expected-hits.tsv");
    let expected = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        expected_hits(2_000).unwrap() == expected,
        "the hits or the workspace have changed. If that is meant, write them anew:\n\
         cargo run -p zettel-search-eval --example expected_hits > {path}"
    );
}
