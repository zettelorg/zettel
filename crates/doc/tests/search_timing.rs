//! How long the analyzer takes. It asserts nothing, because timings on shared machines flake.

use std::hint::black_box;
use std::time::Instant;

use zettel_doc::search::{
    Block, BlockKind, LastWord, ParsedQuery, SearchIn, SnippetWidth, build_snippet, index_page,
    parse_query,
};

const INPUT: &str = "roadmap \"running costs\" 会議 pipel";

fn time(what: &str, run: impl Fn()) -> String {
    let mut times: Vec<_> = (0..100)
        .map(|_| {
            let start = Instant::now();
            run();
            start.elapsed()
        })
        .collect();
    times.sort_unstable();
    format!("{what}: median {:?}, p95 {:?}", times[50], times[95])
}

fn page(bytes: usize) -> String {
    let mut page = String::new();
    for n in 0.. {
        let line = format!(
            "The quarterly roadmap review covers résumé parsing, deployment pipelines and customer \
             feedback; see planning-notes.md for running costs. 東京の会議メモ。 Item{n} differs.\n"
        );
        if page.len() + line.len() > bytes {
            break;
        }
        page.push_str(&line);
    }
    page
}

/// `cargo nextest run --release -p zettel-doc --run-ignored only --no-capture`
#[test]
#[ignore = "prints timings, checks nothing"]
fn timings() {
    let ParsedQuery::Search(query) = parse_query(INPUT, LastWord::InProgress) else {
        panic!("a query");
    };
    let parsing = time("parse_query and to_tsquery", || {
        if let ParsedQuery::Search(query) = parse_query(INPUT, LastWord::InProgress) {
            black_box(query.to_tsquery(SearchIn::WholePage));
        }
    });
    println!("{parsing}");
    for kilobytes in [6, 256] {
        let page = page(kilobytes * 1024);
        let block = Block {
            kind: BlockKind::Text,
            text: &page,
        };
        let indexing = time(&format!("index_page, {kilobytes} KB"), || {
            black_box(index_page("Roadmap", [block]));
        });
        let snippet = time(&format!("build_snippet, {kilobytes} KB"), || {
            black_box(build_snippet(&page, &query, SnippetWidth::default()));
        });
        println!("{indexing}\n{snippet}");
    }
}
