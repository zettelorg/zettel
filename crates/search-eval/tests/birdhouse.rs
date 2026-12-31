//! The gate of the judged queries of a household and a small company: no kind of them does worse than it did, at none of
//! the entrances, in workspaces of several sizes.

use zettel_search_eval::sheets::{below, switcher_sheet};

#[test]
fn no_kind_of_query_does_worse_than_before() {
    let worse = below(include_str!("birdhouse.tsv")).unwrap();
    assert!(
        worse.is_empty(),
        "queries, and how many find their page among the first 1, 3 and 10, and the pages above that nobody wants:\n{}",
        worse.join("\n")
    );
}

/// `web/src/features/switcher/judged.test.ts` compares it with what the switcher shows.
#[test]
fn the_sheet_of_the_switcher_is_what_is_found() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../web/src/features/switcher/judged.tsv"
    );
    let expected = std::fs::read_to_string(path).unwrap_or_default();
    assert!(
        switcher_sheet().unwrap() == expected,
        "the hits have changed. If that is meant, write them anew:\n\
         cargo run --release -p zettel-search-eval --example birdhouse -- switcher > {path}"
    );
}
