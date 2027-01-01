//! Pages that name others: what the model is told of those, and what that leaves of the question and its conversation.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{AiPage, AiTurnNow, AiTurnState, PageId, PageNode};

use super::{RENT, Stage, call, say, words};

fn has(now: &AiTurnNow, page: PageId) -> bool {
    let is_it = |of: &AiPage| matches!(of, AiPage::Readable { id, .. } if *id == page);
    now.turn.sources.iter().any(|source| is_it(&source.page))
}

/// One target is in the trash and the other one closed to the assistant. Neither takes anything from the question, or from the
/// conversation after it.
#[tokio::test]
async fn a_dead_link_takes_nothing_from_a_question_or_its_conversation() -> Result<()> {
    let stage = Stage::new().await?;
    let (child, diary) = (stage.pages.child, stage.pages.diary);
    let links = format!(
        "See [the old one](zettel:page/{}) and [mine](zettel:page/{}).",
        child.0, diary.0
    );
    stage.write(stage.pages.root, &links).await?;
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE id = $1::uuid";
    ensure!(stage.db.run(trash, &[&child.0.to_string()]).await? == 1);

    let now = stage.answered("rent due").await?;
    assert_eq!(now.turn.state, AiTurnState::Done);
    ensure!(words(&now)?.contains("due on the third"), "{now:?}");
    assert!(
        !has(&now, child) && !has(&now, diary),
        "{:?}",
        now.turn.sources
    );
    let sent = stage.sent();
    assert_eq!(sent.len(), 3);
    // The model has the page before it when it answers, and of the two links their words alone.
    ensure!(
        sent[2].contains(RENT) && sent[2].contains("the old one"),
        "{}",
        sent[2]
    );
    ensure!(!sent[2].contains(&child.0.to_string()), "{}", sent[2]);

    stage.answered("rent due").await?;
    let next = &stage.sent()[3];
    ensure!(
        next.contains("Your page says"),
        "the conversation is forgotten: {next}"
    );
    ensure!(!next.contains("Some of the earlier questions"), "{next}");
    stage.close().await
}

/// What an answer rested on is in the trash now. The model is told that something is missing, and not what.
#[tokio::test]
async fn a_model_is_told_when_an_earlier_answer_is_left_out() -> Result<()> {
    let stage = Stage::new().await?;
    stage.answered("rent due").await?;
    let before = stage.sent().len();
    let trash = "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE trashed_at IS NULL";
    ensure!(stage.db.run(trash, &[]).await? > 0);
    stage.answered("And the deposit?").await?;
    let sent = &stage.sent()[before];
    ensure!(!sent.contains("Your page says"), "{sent}");
    ensure!(sent.contains("Some of the earlier questions"), "{sent}");
    stage.close().await
}

/// A list of links to 160 pages. There is still room for what a search finds after it was read.
#[tokio::test]
async fn a_page_with_many_links_leaves_room_for_what_is_found() -> Result<()> {
    let stage = Stage::new().await?;
    let parent = stage.pages.child;
    let mut links = "The inventory:".to_owned();
    for n in 0..160 {
        let new = json!({ "title": format!("Thing {n}"), "place": null, "parent_page_id": parent });
        let new = {
            let mut new = new;
            new.as_object_mut().context("no object")?.remove("place");
            new
        };
        let made = stage.as_member(Method::POST, "/pages", new).await?;
        ensure!(made.status == 201, "{made:?}");
        let made: PageNode = made.json()?;
        links += &format!(" [Thing {n}](zettel:page/{})", made.id.0);
    }
    stage.write(stage.pages.root, &links).await?;
    stage.until_found("inventory", stage.pages.root).await?;
    stage.until_found_by_title("Thing 159").await?;
    stage.provider.script([
        call("search_pages", json!({ "words": "inventory" })),
        call("read_page", json!({ "page": 1 })),
        call("search_pages", json!({ "words": "Thing" })),
        say("There are many [[s1]]."),
    ]);
    let now = stage.answered("What is in the inventory?").await?;
    assert_eq!(now.turn.state, AiTurnState::Done);
    let sent = stage.sent();
    let read = &sent[2];
    ensure!(
        read.contains("Thing 149") && read.contains("(another page)"),
        "{read}"
    );
    // Nothing is said of a page that the answer does not rest on, also not what it is called.
    ensure!(!read.contains("Thing 155"), "{read}");
    let found = &sent[3];
    ensure!(!found.contains("No page was found"), "{found}");
    ensure!(
        found.contains("There are more pages than these 10"),
        "{found}"
    );
    stage.close().await
}

/// The first page of a search is there for the model to see, or it is no source.
#[tokio::test]
async fn nothing_was_found_is_said_with_what_to_do() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.script([
        call("search_pages", json!({ "words": "zeppelin" })),
        say("No."),
    ]);
    let now = stage.answered("Is there a zeppelin?").await?;
    assert!(now.turn.sources.is_empty());
    let last: Value = stage.provider.got().pop().context("nothing")?.body;
    let last = last.to_string();
    ensure!(
        last.contains("Try other words, a synonym or fewer words"),
        "{last}"
    );
    stage.close().await
}
