//! The text of pages, written by people, by `ztl` and by an AI assistant at the same time.
//!
//! The rule is that of `typing`: every line that somebody has written is on the page once, unless somebody who
//! has read it has taken it away.

mod assistants;
mod breaking;
mod greedy;
mod history;
#[cfg(test)]
mod measure;
mod programs;
mod recovery;
mod together;

use anyhow::{Context as _, Result};
use zettel_api::PageId;
use zettel_e2e::{Settings, Stage, until};
use zettel_test_support::TestDb;
use zettel_test_support::page_client::Address;

/// Where a page is.
fn at(stage: &Stage, page: PageId) -> Address {
    Address {
        server: stage.server.settings().address(),
        workspace: stage.world.a.id,
        page,
    }
}

/// A server that gives memory back as the one in the container image does, and thinks that it has 1 GiB.
async fn as_in_the_image() -> Result<Stage> {
    let db = TestDb::new().await?;
    let settings = Settings::new(&db.url())?
        .set("MALLOC_MMAP_THRESHOLD_", "131072")
        .set("MALLOC_ARENA_MAX", "2")
        .set("ZETTEL_MEMORY", "1GiB");
    Stage::with(db, &settings).await
}

/// What such a server may have at most, in MiB. Most of it is for the pages that are open.
const MOST: usize = 950;
/// What reading and copying may add to that.
const MOST_MORE: usize = 400;

/// The most memory that the server has had, in MiB.
fn peak(stage: &Stage) -> Result<usize> {
    let status = std::fs::read_to_string(format!("/proc/{}/status", stage.server.id()?))?;
    let line = status.lines().find_map(|line| line.strip_prefix("VmHWM:"));
    let kib = line.context("no memory")?.trim().trim_end_matches(" kB");
    Ok(kib.parse::<usize>()? / 1024)
}

/// Waits until everything is made of these pages that is made of a page after it was changed.
async fn settled(stage: &Stage, pages: &[PageId]) -> Result<()> {
    let behind = "SELECT 1::text FROM page_doc d LEFT JOIN page_projection p USING (page_id)
                   WHERE d.page_id = ANY(string_to_array($1, ' ')::uuid[]) AND p.page_id IS NULL";
    let ids: Vec<_> = pages.iter().map(|page| page.0.to_string()).collect();
    let ids = ids.join(" ");
    until("the pages are settled", async || {
        Ok(stage.db.texts(behind, &[&ids]).await?.is_empty())
    })
    .await
}

/// What a page says, a line for each of its paragraphs.
fn lines(markdown: &str) -> Vec<String> {
    let lines = markdown.lines().filter(|line| !line.is_empty());
    lines.map(str::to_owned).collect()
}

/// Waits a moment that is another one each time, so that programs do not go in step.
async fn think(round: usize) -> Result<()> {
    let moment = std::time::Duration::from_millis(3 + 11 * (round as u64 % 4));
    tokio::time::sleep(moment).await;
    Ok(())
}
