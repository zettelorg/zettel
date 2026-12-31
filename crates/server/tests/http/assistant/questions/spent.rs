//! What a question takes of the day, whatever becomes of it, and programs that take less than others.

use anyhow::{Context as _, Result, ensure};
use serde_json::json;
use zettel_ai_mock::Misbehaviour;
use zettel_api::{AiTurnFailure, AiTurnState};

use super::{Stage, call, one, words};

/// What was counted for the member so far.
async fn counted(stage: &Stage) -> Result<i64> {
    let sql = "SELECT coalesce(sum(counted), 0)::text FROM ai_usage";
    Ok(one(stage.db.texts(sql, &[]).await?)?
        .context("null")?
        .parse()?)
}

/// The provider had read the question when it broke off, and is paid for that, also if nobody saw a word.
#[tokio::test]
async fn what_a_broken_answer_took_is_counted() -> Result<()> {
    let stage = Stage::new().await?;
    for protocol in ["compatible", "claude"] {
        stage.speaks(protocol).await?;
        for (how, is_paid) in [
            (Misbehaviour::FailInside, true),
            (Misbehaviour::BreakOff, true),
            (Misbehaviour::Refuse(429), false),
            (Misbehaviour::Refuse(500), false),
        ] {
            let before = counted(&stage).await?;
            stage.provider.misbehave(how.clone());
            let now = stage.answered("rent due").await?;
            ensure!(
                matches!(now.turn.state, AiTurnState::Failed { .. }),
                "{now:?}"
            );
            let took = counted(&stage).await? - before;
            assert_eq!(took > 0, is_paid, "{protocol} {how:?}: {took}");
        }
    }
    stage.close().await
}

/// The check asks for less than a question does, and says that such a model works.
#[tokio::test]
async fn a_model_that_writes_less_than_others_answers_all_the_same() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.misbehave(Misbehaviour::AtMost(4_096));
    for protocol in ["compatible", "claude"] {
        stage.speaks(protocol).await?;
        let before = stage.provider.got().len();
        let now = stage.answered("rent due").await?;
        assert_eq!(now.turn.state, AiTurnState::Done, "{protocol}");
        // It is asked for more once, and not again for the same question.
        let got = stage.provider.got().split_off(before);
        assert_eq!(got.len(), 4, "{protocol}");
    }
    stage.close().await
}

/// It is told in a field that it may call nothing, and in words, and calls. What it has found is not lost.
#[tokio::test]
async fn a_program_that_calls_when_it_may_not_answers_without_tools() -> Result<()> {
    let stage = Stage::new().await?;
    let search = || call("search_pages", json!({ "words": "rent" }));
    stage.provider.script((0..11).map(|_| search()));
    let now = stage.answered("rent due").await?;
    assert_eq!(now.turn.state, AiTurnState::Done, "{now:?}");
    let got = stage.provider.got();
    assert_eq!(got.len(), 12);
    let told = got[10].body.to_string();
    ensure!(
        got[10].body["tools"].is_array() && told.contains("the last look-up"),
        "{told}"
    );
    let last = got[11].body.to_string();
    ensure!(got[11].body["tools"].is_null(), "{last}");
    ensure!(
        !last.contains("tool_call") && last.contains("due on the third"),
        "{last}"
    );
    stage.close().await
}

/// Nearly all of the day is used when it has found something. It answers briefly with that.
#[tokio::test]
async fn what_was_found_is_not_lost_when_the_day_is_nearly_over() -> Result<()> {
    let stage = Stage::new().await?;
    let limit = "UPDATE ai_connections SET person_daily_tokens = 100000";
    stage.db.run(limit, &[]).await?;
    stage.provider.hold();
    let turn = stage.begin("rent due").await?;
    stage.until_held().await?;
    stage.provider.let_go();
    let is_second = async || Ok(stage.sent().len() == 2);
    zettel_test_support::until("the search is sent", is_second).await?;
    stage.until_held().await?;
    stage
        .db
        .run("UPDATE ai_usage SET counted = counted + 91500", &[])
        .await?;
    stage.provider.let_go_of_all();
    let now = stage.follow(turn).await?;
    assert_eq!(now.turn.state, AiTurnState::Done, "{now:?}");
    ensure!(words(&now)?.contains("due on the third"), "{now:?}");
    let last = stage.provider.got().pop().context("nothing was sent")?.body;
    assert_eq!(last["max_completion_tokens"], 2_000);
    ensure!(counted(&stage).await? <= 100_000);
    stage.close().await
}

/// Not the conversation is too long, but the limit too small: another day and another conversation change nothing.
#[tokio::test]
async fn a_limit_that_no_question_fits_into_is_called_that() -> Result<()> {
    let stage = Stage::new().await?;
    let limit = "UPDATE ai_connections SET person_daily_tokens = 3000";
    stage.db.run(limit, &[]).await?;
    let now = stage.answered("rent due").await?;
    let why = AiTurnFailure::LimitTooSmall;
    assert_eq!(now.turn.state, AiTurnState::Failed { why });
    assert!(stage.provider.got().is_empty());
    stage.close().await
}
