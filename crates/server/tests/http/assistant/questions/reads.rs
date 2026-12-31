//! What a question is answered from: what its person can read, through the assistant, at each moment.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_api::{AiConversationTurns, AiLookup, AiPage, AiTurnState};

use super::{RENT, Stage, call, one, say, words};

#[tokio::test]
async fn a_question_is_answered_from_the_pages_with_the_page_it_came_from() -> Result<()> {
    let stage = Stage::new().await?;
    let root = stage.pages.root;
    for protocol in ["compatible", "claude"] {
        stage.speaks(protocol).await?;
        let before = stage.sent().len();
        // Before anybody asks, nothing of the page is anywhere: the first call has the question alone.
        let now = stage.answered("rent due").await?;
        assert_eq!(now.turn.state, AiTurnState::Done, "{protocol}: {now:?}");
        assert!(!stage.sent()[0].contains("of each month"));
        let said = words(&now)?;
        assert!(
            said.contains("due on the third") && said.contains("[1]"),
            "{said}"
        );
        let source = now.turn.sources.iter().find(|source| source.number == 1);
        let AiPage::Readable { id, .. } = &source.context("no source")?.page else {
            anyhow::bail!("{now:?}");
        };
        assert_eq!(*id, root);
        let kinds = now.turn.looked_up.iter().map(|it| match it {
            AiLookup::Search { words } => words.as_str().to_owned(),
            AiLookup::Page { .. } => "page".to_owned(),
            other @ (AiLookup::Spaces | AiLookup::Tags | AiLookup::Recent) => format!("{other:?}"),
        });
        let kinds: Vec<_> = kinds.collect();
        assert_eq!(kinds, ["rent due", "page"], "{protocol}");
        // Three calls: the search, the page, the answer. Nothing says who asked, or where this server is.
        let sent = stage.sent().split_off(before);
        assert_eq!(sent.len(), 3, "{protocol}");
        assert!(sent[2].contains(RENT), "{}", sent[2]);
        let member = &stage.world.a.member;
        for told in [
            member.email.as_str(),
            &member.id.0.to_string(),
            "localhost:8080",
        ] {
            assert!(
                sent.iter().all(|sent| !sent.contains(told)),
                "{told} is sent"
            );
        }
    }
    // What it took is counted once, for the person and the day.
    let used = "SELECT concat_ws(' ', counted, input_tokens, output_tokens) FROM ai_usage";
    let used = one(stage.db.texts(used, &[]).await?)?;
    assert_eq!(used.as_deref(), Some("78 54 24"));

    // The next question is asked with the one before it, and the answer rests on that page through it.
    stage.provider.script([say("Shorter: the third [[s1]].")]);
    let next = stage.answered("Say that in one line").await?;
    assert_eq!(words(&next)?, "Shorter: the third [1].");
    // The other pages are those below it, which it names.
    let numbers: Vec<_> = next.turn.sources.iter().map(|it| it.number).collect();
    assert_eq!(numbers, [1, 2, 3]);
    assert!(next.turn.sources.iter().all(|source| source.from_earlier));
    let last = stage.sent().pop().context("nothing was sent")?;
    assert!(last.contains("Your page says"), "{last}");
    // The whole conversation is stored as it was read.
    let rest = format!("/assistant/conversations/{}", stage.conversation.0);
    let read = stage.as_member(Method::GET, &rest, Value::Null).await?;
    let read: AiConversationTurns = read.json()?;
    assert_eq!(read.items.len(), 3);
    assert_eq!(read.items[0].id, next.turn.id);
    stage.close().await
}

/// The member can read the page, and has not opened that space to the assistant.
#[tokio::test]
async fn nothing_of_a_space_that_is_closed_to_the_assistant_goes_anywhere() -> Result<()> {
    let stage = Stage::new().await?;
    let diary = stage.pages.diary;
    stage.write(diary, "A secret about the rent.").await?;
    stage.until_found("secret", diary).await?;
    let now = stage.answered("secret").await?;
    assert_eq!(words(&now)?, "There is nothing about that in your pages.");
    // Nor by a number that a model makes up, or that is of no page that it was shown.
    stage.provider.script([
        call("read_page", json!({ "page": 1 })),
        call("read_page", json!({ "page": diary.0 })),
        call("get_page", json!({ "page_id": diary.0 })),
        say("It says a lot [[s1]] [[s7]]."),
    ]);
    let now = stage.answered("And now?").await?;
    assert!(now.turn.sources.is_empty(), "{:?}", now.turn.sources);
    assert_eq!(words(&now)?, "It says a lot  .");
    let sent = stage.sent().concat();
    assert!(!sent.contains("A secret about"), "{sent}");
    stage.close().await
}

/// The page is shared away after the model has seen a piece of it, and before it is asked again.
#[tokio::test]
async fn what_is_taken_away_in_the_middle_goes_to_no_model_again() -> Result<()> {
    let stage = Stage::new().await?;
    let space = stage.pages.team.id.0.to_string();
    for (take, back) in [
        (
            "UPDATE spaces SET assistant = 'closed' WHERE id = $1::uuid",
            "UPDATE spaces SET assistant = 'open' WHERE id = $1::uuid",
        ),
        (
            "UPDATE pages SET trashed_at = now(), trash_root_id = id WHERE space_id = $1::uuid AND trashed_at IS NULL",
            "UPDATE pages SET trashed_at = NULL, trash_root_id = NULL WHERE space_id = $1::uuid",
        ),
    ] {
        let before = stage.sent().len();
        stage.provider.hold();
        let turn = stage.begin("rent due").await?;
        stage.until_held().await?;
        stage.provider.let_go();
        // Now it has searched, and the next request has a piece of the page in it.
        let is_second = async || Ok(stage.sent().len() == before + 2);
        zettel_test_support::until("the search is sent", is_second).await?;
        stage.until_held().await?;
        ensure!(stage.db.run(take, &[&space]).await? > 0, "{take}");
        // It wants to read that page, and gets nothing. The request after that has forgotten what the search found.
        for _ in 0..4 {
            stage.provider.let_go();
        }
        let now = stage.follow(turn).await?;
        assert_eq!(now.turn.state, AiTurnState::Done, "{now:?}");
        let sent = stage.sent().split_off(before);
        assert!(sent[1].contains("due on the third"), "{}", sent[1]);
        for later in &sent[2..] {
            assert!(!later.contains("due on the third"), "{later}");
        }
        assert!(!words(&now)?.contains("third"));
        ensure!(stage.db.run(back, &[&space]).await? > 0, "{back}");
        stage.provider.let_go_of_all();
    }
    stage.close().await
}
