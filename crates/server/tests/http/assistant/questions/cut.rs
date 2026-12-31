//! A page that is longer than there is room for: the model can read on, and what it was not shown is no source.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::{AiPage, AiTurnNow, AiTurnState};

use super::{Stage, call, say};

/// The number that stands at the cut.
fn cut_at(sent: &str) -> Result<u32> {
    let (_, at) = sent.split_once("part 1, from ").context("it is not cut")?;
    let digits = at.split(|c: char| !c.is_ascii_digit()).next();
    Ok(digits.context("no number")?.parse()?)
}

#[tokio::test]
async fn a_model_reads_on_where_a_part_was_cut() -> Result<()> {
    let stage = Stage::new().await?;
    let child = stage.pages.child;
    let line = "A line of the inventory that says nothing of what is asked. ";
    let long = format!(
        "{}The heron is in [Child](zettel:page/{}).",
        line.repeat(640),
        child.0
    );
    stage.write(stage.pages.root, &long).await?;
    stage.until_found("inventory", stage.pages.root).await?;
    let search = || call("search_pages", json!({ "words": "inventory" }));
    let names_the_child = |now: &AiTurnNow| {
        let is_it = |page: &AiPage| matches!(page, AiPage::Readable { id, .. } if *id == child);
        now.turn.sources.iter().any(|source| is_it(&source.page))
    };

    stage.provider.script([
        search(),
        call("read_page", json!({ "page": 1 })),
        say("I have not seen it all."),
    ]);
    let now = stage.answered("Where is the heron?").await?;
    assert_eq!(now.turn.state, AiTurnState::Done);
    let sent = stage.sent().pop().context("nothing was sent")?;
    ensure!(
        !sent.contains("The heron is in"),
        "all of it was there at once"
    );
    let at = cut_at(&sent)?;
    assert!(
        !names_the_child(&now),
        "it was never shown: {:?}",
        now.turn.sources
    );

    stage.provider.script([
        search(),
        call("read_page", json!({ "page": 1, "part": 1, "from": at })),
        say("There [[s1]]."),
    ]);
    let now = stage.answered("Read on").await?;
    let sent = stage.sent().pop().context("nothing was sent")?;
    ensure!(sent.contains("The heron is in"), "{sent}");
    assert!(names_the_child(&now), "{:?}", now.turn.sources);
    stage.close().await
}
