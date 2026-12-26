//! The text of pages, written by people, by `ztl` and by an AI assistant at the same time.
//!
//! The rule is that of `typing`: every line that somebody has written is on the page once, unless somebody who
//! has read it has taken it away.

mod breaking;
mod greedy;
#[cfg(test)]
mod measure;
mod programs;
mod recovery;
mod together;

use anyhow::Result;
use zettel_api::PageId;
use zettel_e2e::{Settings, Stage};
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
