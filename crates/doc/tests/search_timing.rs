//! How long the analyzer takes. It asserts nothing, because timings on shared machines flake.

use std::hint::black_box;
use std::time::Instant;

use zettel_doc::search::{
    Block, BlockKind, Candidate, Confirmation, LastWord, LimitedPages, ParsedQuery, SearchIn,
    SnippetWidth, build_snippet, index_page, parse_query,
};

const INPUT: &str = "roadmap \"running costs\" 会議 pipel";

const RUSSIAN_INPUT: &str = "квартальные отчёты встречи проекта заметки решения бюджета команды сроки \\
     отсутствующее -исключение";

fn russian_page(bytes: usize) -> String {
    let line = "На встрече команда обсуждала квартальный отчёт, бюджет проекта и новые сроки. \
                Заметки о решениях хранятся здесь; путешествия планируются отдельно.\n";
    line.repeat(bytes / line.len())
}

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
            black_box(build_snippet(&[block], &query, SnippetWidth::default()));
        });
        println!("{indexing}\n{snippet}");
    }
    // The worst case for results: many words with costly stems, one of them missing, so that
    // reading never stops early.
    let ParsedQuery::Search(query) = parse_query(RUSSIAN_INPUT, LastWord::Complete) else {
        panic!("a query");
    };
    let pages: Vec<String> = (0..20).map(|_| russian_page(256 * 1024)).collect();
    let bodies: Vec<[Block<'_>; 1]> = pages
        .iter()
        .map(|text| {
            [Block {
                kind: BlockKind::Text,
                text,
            }]
        })
        .collect();
    let snippets = time("20 snippets, 256 KB Russian pages, 10 words", || {
        for body in &bodies {
            black_box(build_snippet(body, &query, SnippetWidth::default()));
        }
    });
    let confirmed = time("as many candidates as one search reads", || {
        let LimitedPages::Check(mut search) = query.limited_pages() else {
            return;
        };
        for body in bodies.iter().cycle() {
            let candidate = Candidate::new(());
            let confirmation = search.confirm(candidate, "", body, SnippetWidth::default());
            if matches!(confirmation, Confirmation::Unchecked(_)) {
                break;
            }
        }
    });
    println!("{snippets}\n{confirmed}");
}
