//! How well and how fast titles are found in a workspace of any size:
//! `cargo run --release -p zettel-search-eval --example titles -- 125000`.
//!
//! It asks every beginning of every judged query, as somebody types it.

use std::io::Write as _;
use std::time::{Duration, Instant};

use zettel_search_eval::corpus::Corpus;
use zettel_search_eval::judge::judge;
use zettel_search_eval::titles::{independent_queries, index, queries, readable};

fn main() -> anyhow::Result<()> {
    let size = std::env::args().nth(1);
    let size = size.map_or(Ok(20_000), |size| size.parse())?;
    let mut out = std::io::stdout();
    let corpus = Corpus::new(1, size)?;
    let pages: Vec<_> = readable(&corpus).collect();
    let start = Instant::now();
    let index = index(&pages);
    writeln!(
        out,
        "{} titles, loaded in {:.0?}",
        pages.len(),
        start.elapsed()
    )?;
    for (name, queries) in [("own", queries()?), ("independent", independent_queries()?)] {
        let mut times: Vec<Duration> = Vec::new();
        let outcome = judge(&queries, &corpus, |text| {
            let mut found = Vec::new();
            let ends = text.char_indices().map(|(at, c)| at + c.len_utf8());
            for typed in ends.filter_map(|end| text.get(..end)) {
                let start = Instant::now();
                found = index.search(typed);
                times.push(start.elapsed());
            }
            found.into_iter().map(|hit| hit.number).collect()
        });
        times.sort_unstable();
        let time = |percent: usize| times.get((times.len() - 1) * percent / 100);
        writeln!(out, "{name}: {:?}", outcome.report.words)?;
        writeln!(
            out,
            "  per key: median {:.1?}, p95 {:.1?}, worst {:.1?}",
            time(50),
            time(95),
            time(100)
        )?;
        writeln!(out, "  hidden pages found: {}", outcome.leaks.len())?;
        if name == "own" {
            writeln!(out, "  not in the first three: {:?}", outcome.misses)?;
        }
    }
    Ok(())
}
