//! How long people wait for a search. Run by hand, in a release build:
//!
//! ```text
//! ZETTEL_SEARCH_PAGES=125000 cargo nextest run --release --profile journeys -p zettel-server --test search \
//!   --run-ignored only --no-capture
//! ```
//!
//! Four in five of these pages are in the workspace in which Ana searches, so that is 100,000 of them.

use std::io::Write as _;
use std::time::{Duration, Instant};
use zettel_test_support::{AS_LONG_AS_IT_TAKES, until};

use anyhow::{Context as _, Result};
use tempfile::TempDir;
use zettel_search_eval::corpus::{Corpus, ana_can_read};
use zettel_search_eval::data::{Query, independent_queries, notes_queries, queries};
use zettel_search_eval::texts::page_id;

use super::corpus::Library;
use super::spread;

fn say(what: &str, times: Vec<Duration>) -> Result<()> {
    let count = times.len();
    writeln!(std::io::stdout(), "{what}: {} ({count})", spread(times))?;
    Ok(())
}

fn say_once(what: &str, began: Instant) -> Result<()> {
    writeln!(std::io::stdout(), "{what}: {:.1?}", began.elapsed())?;
    Ok(())
}

fn system() -> Result<()> {
    let load = std::fs::read_to_string("/proc/loadavg")?;
    let status = std::fs::read_to_string("/proc/self/status")?;
    let memory = status.lines().find(|line| line.starts_with("RssAnon"));
    writeln!(
        std::io::stdout(),
        "  load {}, {}",
        load.trim(),
        memory.unwrap_or_default()
    )?;
    Ok(())
}

/// Whole queries, and then every third beginning of each, as somebody types it.
async fn ask(library: &Library, name: &str, queries: &[Query]) -> Result<()> {
    let (mut whole, mut keys) = (Vec::new(), Vec::new());
    for query in queries {
        whole.push(library.ana.search(&query.text).await?.1);
    }
    for query in queries {
        let ends = query.text.char_indices().map(|(at, c)| at + c.len_utf8());
        for end in ends.step_by(3) {
            keys.push(library.ana.search(&query.text[..end]).await?.1);
        }
    }
    say(&format!("{name}, whole queries"), whole)?;
    say(&format!("{name}, every third key"), keys)
}

/// From the answer to somebody who gives a page a title, to the first search that finds it.
async fn edits(library: &Library, corpus: &Corpus) -> Result<()> {
    let mut times = Vec::new();
    let hers = (0..).filter(|number| ana_can_read(corpus.page(*number).list));
    for number in hers.take(20) {
        let title = format!("Quite new {number}");
        let page = page_id(number).0.to_string();
        library.rename(&page, &title).await?;
        let began = Instant::now();
        until("a search finds the new title", async || {
            Ok(library.first(&title).await?.as_deref() == Some(&title))
        })
        .await?;
        times.push(began.elapsed());
    }
    say("from a new title to a search that finds it", times)
}

impl Library {
    async fn first(&self, text: &str) -> Result<Option<String>> {
        let (answer, _) = self.ana.search(text).await?;
        Ok(answer
            .hits
            .first()
            .map(|hit| hit.page.title.as_str().to_owned()))
    }

    async fn rename(&self, page: &str, title: &str) -> Result<()> {
        let edit = serde_json::json!({ "edit": "set_title", "title": title });
        let request = axum::http::Request::builder()
            .method("PATCH")
            .uri(format!(
                "/api/workspaces/{}/pages/{page}",
                self.workspace.id.0
            ))
            .header("cookie", self.workspace.member.cookie())
            .header("content-type", "application/json")
            .header("sec-fetch-site", "same-origin")
            .body(axum::body::Body::from(edit.to_string()))?;
        let router = zettel_server::router(self.state.clone());
        let answer = tower::ServiceExt::oneshot(router, request).await?;
        anyhow::ensure!(answer.status().is_success(), "{answer:?}");
        Ok(())
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "prints timings"]
async fn how_long_a_search_takes() -> Result<()> {
    let pages = std::env::var("ZETTEL_SEARCH_PAGES").context("ZETTEL_SEARCH_PAGES")?;
    let corpus = Corpus::new(1, pages.parse()?)?.with_notes()?;
    let home = TempDir::new()?;
    let cache = home.path().join("cache");
    let mut library = Library::new(&corpus, Some(&cache)).await?;
    system()?;
    let began = Instant::now();
    library.ana.search("plan").await?;
    say_once("the first answer, from an index that begins", began)?;
    library.until_ready(AS_LONG_AS_IT_TAKES).await?;
    say_once("every page is read", began)?;
    system()?;
    for (name, queries) in [
        ("own", queries()?),
        ("independent", independent_queries()?),
        ("notes", notes_queries()?),
    ] {
        ask(&library, name, &queries).await?;
        system()?;
    }
    for text in ["a", "s", "co", "the", "consernt", "to be with you", ""] {
        let mut times = Vec::new();
        for _ in 0..7 {
            times.push(library.ana.search(text).await?.1);
        }
        say(&format!("{text:?}"), times)?;
    }
    edits(&library, &corpus).await?;
    library.restart(Some(&cache)).await;
    let began = Instant::now();
    library.ana.search("plan").await?;
    say_once("the first answer after a restart", began)?;
    library.until_ready(AS_LONG_AS_IT_TAKES).await?;
    say_once("and with every page", began)?;
    system()?;
    library.close().await
}
