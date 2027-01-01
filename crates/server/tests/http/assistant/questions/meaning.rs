//! What the assistant is told of pages that say the same in other words.

use std::sync::Arc;

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_api::AiTurnState;
use zettel_embed_mock::MockModel;
use zettel_server::{Cpu, Meaning};
use zettel_test_support::fixtures::{Bodies, Comments, Tree, paragraph, words};
use zettel_test_support::until;

use super::{Stage, call, say};

/// Pages that have all words come first, then those that mean the same, and then those that lack a word. One that is both has
/// the better place, and is told with what it lacks. What people say is told to nobody here, and nothing of a closed space.
#[tokio::test]
async fn the_assistant_knows_which_pages_only_mean_the_same() -> Result<()> {
    let mut stage = Stage::new().await?;
    let tree = Tree::new(&stage.db, &stage.world.a);
    let bodies = Bodies::new(&stage.db, &stage.world.a).await?;
    let (team, closed) = (stage.pages.team.top(), stage.pages.private.top());
    let mut made = Vec::new();
    for (parent, title, text) in [
        (team, "Sick", "Payment due"),
        (team, "Payments", "Unwell"),
        (team, "Absence", "Ill"),
        (team, "Garden", "Water it"),
        (closed, "Hidden", "Unwell payment"),
    ] {
        let page = tree.page(parent, title).await?;
        bodies.write(page, &[paragraph(text)]).await?;
        made.push(page);
    }
    let garden = *made.get(3).context("five were made")?;
    let comments = Comments::new(&stage.db, &stage.world.a);
    let owner = &stage.world.a.owner;
    comments
        .thread(garden, owner, &words("Ill payment"))
        .await?;
    // The server that begins now finds all of that.
    stage.app.stop().await;
    let model = MockModel::new().same(&["sick", "ill", "unwell"]);
    let app = crate::support::App::with_rooms(&stage.db).await?;
    let meaning = Meaning::for_tests(app.database().clone(), Cpu::default(), Arc::new(model));
    stage.app = app.knowing(&meaning)?;
    until("every page was read", async || Ok(meaning.is_settled())).await?;
    stage.until_found("sick payment", made[0]).await?;

    stage.provider.script([
        call("search_pages", json!({ "words": "sick payment" })),
        say("Nobody says [[s1]]."),
    ]);
    let now = stage.answered("Who pays when I am sick?").await?;
    ensure!(now.turn.state == AiTurnState::Done, "{now:?}");
    let sent = stage.sent().pop().context("nothing")?;
    let places: Vec<usize> = ["] Sick", "] Payments", "] Absence"]
        .iter()
        .filter_map(|title| sent.find(title))
        .collect();
    ensure!(places.len() == 3, "{sent}");
    ensure!(sent.matches("] Payments").count() == 1, "{sent}");
    ensure!(
        sent.contains("Found by meaning: read it before you rely on it."),
        "{sent}"
    );
    for hidden in ["Hidden", "Ill payment", "Garden"] {
        ensure!(!sent.contains(hidden), "{hidden}: {sent}");
    }
    meaning.stop().await;
    stage.close().await
}
