//! Whether Ana finds what she looks for.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Result, ensure};
use futures_util::{StreamExt as _, TryStreamExt as _, stream};
use zettel_search_eval::corpus::{Corpus, ana_can_read};
use zettel_search_eval::data::{Query, independent_queries, notes_queries, queries};
use zettel_search_eval::judge::{Outcome, judge};
use zettel_search_eval::texts::number_of;
use zettel_text::title_words;

use super::corpus::Library;

/// Pages of all workspaces of the corpus, of which Ana reads 14,231.
const PAGES: u32 = 20_000;

/// Far longer than reading them takes beside other tests, and less than nextest gives this binary
/// (`.config/nextest.toml`), so that a failure says what it waited for.
const READ_WITHIN: Duration = Duration::from_secs(230);
/// How many searches of one person run at the same time.
const AT_ONCE: usize = 4;

/// Asks some queries, and fails if fewer than `wanted` of 100 find their page among the first 1, 3 and 10. Raise a
/// number when search gets better; never lower one.
async fn gate(corpus: &Corpus, sets: Vec<(&str, Vec<Query>, [f64; 3])>) -> Result<()> {
    let library = Library::new(corpus, None).await?;
    library.until_ready(READ_WITHIN).await?;
    for (name, queries, wanted) in sets {
        let ask = |query: Query| {
            let ana = library.ana.clone();
            async move {
                let (answer, _) = ana.search(&query.text).await?;
                let numbers: Vec<u32> = answer
                    .items
                    .iter()
                    .map(|hit| number_of(hit.page.id))
                    .collect();
                anyhow::Ok((query.text, numbers))
            }
        };
        let asked = stream::iter(queries.clone())
            .map(ask)
            .buffer_unordered(AT_ONCE);
        let found: HashMap<String, Vec<u32>> = asked.try_collect().await?;
        let outcome = judge(&queries, corpus, |text| {
            found.get(text).cloned().unwrap_or_default()
        });
        ensure!(outcome.leaks.is_empty(), "{:?}", outcome.leaks);
        let rates = percent(&outcome);
        ensure!(
            rates
                .iter()
                .zip(&wanted)
                .all(|(rate, wanted)| rate >= wanted),
            "{name}: only {rates:.1?} of 100 instead of {wanted:.1?}, not found: {:#?}",
            outcome.misses
        );
    }
    pasted(&library, corpus).await?;
    library.close().await
}

/// Whoever pastes a title finds that page first, among all those that have some of its words. Two pages with the
/// same words cannot be told apart by them.
async fn pasted(library: &Library, corpus: &Corpus) -> Result<()> {
    let words = |title: &str| -> Vec<String> {
        let words = title_words(title).words;
        words.iter().map(|word| word.text().to_owned()).collect()
    };
    let hers = (0..corpus.size())
        .step_by(97)
        .map(|number| corpus.page(number));
    let hers = hers.filter(|page| page.workspace == 0 && ana_can_read(page.list));
    let mut asked = 0;
    for page in hers.filter(|page| !words(&page.title).is_empty()) {
        let (answer, _) = library.ana.search(&page.title).await?;
        let first = answer
            .items
            .first()
            .map(|hit| words(hit.page.title.as_str()));
        ensure!(
            first == Some(words(&page.title)),
            "{:?}: {first:?}",
            page.title
        );
        asked += 1;
    }
    ensure!(asked > 80, "only {asked} titles");
    Ok(())
}

fn percent(outcome: &Outcome) -> [f64; 3] {
    let words = &outcome.report.words;
    let percent = |found: u32| f64::from(found) * 100.0 / f64::from(words.queries);
    [words.top1, words.top3, words.top10].map(percent)
}

/// The same numbers as for the index alone, in `crates/search-eval/tests/texts.rs`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quality_of_what_the_server_finds() -> Result<()> {
    let corpus = Corpus::new(1, PAGES)?;
    let own = ("own", queries()?, [92.0, 93.0, 96.0]);
    let independent = ("independent", independent_queries()?, [75.0, 84.0, 92.0]);
    gate(&corpus, vec![own, independent]).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn quality_of_what_a_family_finds() -> Result<()> {
    let corpus = Corpus::new(1, PAGES)?.with_notes()?;
    gate(
        &corpus,
        vec![("notes", notes_queries()?, [92.0, 95.0, 96.0])],
    )
    .await
}
