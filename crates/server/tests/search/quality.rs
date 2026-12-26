//! Whether Ana finds what she looks for.

use std::collections::HashMap;
use std::io::Write as _;
use std::time::{Duration, Instant};

use anyhow::{Context as _, Result, ensure};
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use zettel_search_eval::corpus::Corpus;
use zettel_search_eval::data::{Query, independent_queries, notes_queries, queries};
use zettel_search_eval::judge::{Outcome, judge};
use zettel_search_eval::texts::number_of;

use super::corpus::Library;

/// Pages of all workspaces of the corpus, of which Ana reads 14,231. For measuring by hand it can be more:
/// `ZETTEL_SEARCH_PAGES=125000 cargo nextest run --release --profile journeys -p zettel-server --test search
/// --no-capture quality`. The gate holds for this number only.
const PAGES: u32 = 20_000;

fn size() -> Result<u32> {
    match std::env::var("ZETTEL_SEARCH_PAGES") {
        Ok(pages) => pages.parse().context("ZETTEL_SEARCH_PAGES"),
        Err(_) => Ok(PAGES),
    }
}

/// Asks some queries, and fails if fewer than `wanted` of 100 find their page among the first 1, 3 and 10. Raise a
/// number when search gets better; never lower one.
async fn gate(corpus: &Corpus, sets: Vec<(&str, Vec<Query>, [f64; 3])>) -> Result<()> {
    let library = Library::new(corpus).await?;
    let began = Instant::now();
    // The first answer comes before all pages are read, and says so.
    while library.ana.search("plan").await?.0.index != zettel_api::IndexState::Ready {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    writeln!(
        std::io::stdout(),
        "{} pages are read after {:.1?}",
        corpus.size(),
        began.elapsed()
    )?;
    for (name, queries, wanted) in sets {
        // As many as one person may ask at the same time. Measuring by hand, one after the other.
        let at_once = if corpus.size() > PAGES * 2 { 1 } else { 4 };
        let ask = |query: Query| {
            let ana = library.ana.clone();
            async move {
                let (answer, took) = ana.search(&query.text).await?;
                let numbers: Vec<u32> = answer
                    .hits
                    .iter()
                    .map(|hit| number_of(hit.page.id))
                    .collect();
                anyhow::Ok((query.text, (numbers, took)))
            }
        };
        let asked = stream::iter(queries.clone())
            .map(ask)
            .buffer_unordered(at_once);
        let found: HashMap<String, (Vec<u32>, Duration)> = asked.try_collect().await?;
        let times = found.values().map(|(_, took)| *took).collect();
        let outcome = judge(&queries, corpus, |text| {
            found
                .get(text)
                .map(|(numbers, _)| numbers.clone())
                .unwrap_or_default()
        });
        ensure!(outcome.leaks.is_empty(), "{:?}", outcome.leaks);
        let rates = percent(&outcome);
        writeln!(
            std::io::stdout(),
            "{name}: {rates:.1?} of 100, {}",
            spread(times)
        )?;
        ensure!(
            corpus.size() > PAGES * 2
                || rates
                    .iter()
                    .zip(&wanted)
                    .all(|(rate, wanted)| rate >= wanted),
            "only {rates:.1?} of 100 instead of {wanted:.1?}, not found: {:#?}",
            outcome.misses
        );
    }
    library.close().await
}

fn percent(outcome: &Outcome) -> [f64; 3] {
    let words = &outcome.report.words;
    let percent = |found: u32| f64::from(found) * 100.0 / f64::from(words.queries);
    [words.top1, words.top3, words.top10].map(percent)
}

pub(super) fn spread(mut times: Vec<Duration>) -> String {
    times.sort_unstable();
    let time = |percent: usize| {
        let at = times.len().saturating_sub(1) * percent / 100;
        times.get(at).copied().unwrap_or_default()
    };
    format!(
        "median {:.1?}, p95 {:.1?}, worst {:.1?}",
        time(50),
        time(95),
        time(100)
    )
}

/// The same numbers as for the index alone, in `crates/search-eval/tests/texts.rs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quality_of_what_the_server_finds() -> Result<()> {
    let corpus = Corpus::new(1, size()?)?;
    let own = ("own", queries()?, [92.0, 93.0, 96.0]);
    let independent = ("independent", independent_queries()?, [75.0, 84.0, 92.0]);
    gate(&corpus, vec![own, independent]).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quality_of_what_a_family_finds() -> Result<()> {
    let corpus = Corpus::new(1, size()?)?.with_notes()?;
    gate(
        &corpus,
        vec![("notes", notes_queries()?, [92.0, 95.0, 96.0])],
    )
    .await
}
