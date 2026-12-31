//! How a question ends: with an answer, by its person, or for a reason of somebody else. It always does, once, and the
//! next one can be asked.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_ai_mock::{Misbehaviour, Step};
use zettel_api::{
    AiConversationList, AiRevision, AiRunningTurn, AiTurnFailure, AiTurnState, ApiErrorCode,
};
use zettel_test_support::until;

use super::{Stage, say, words};
use crate::tenancy::send;

const fn failed(why: AiTurnFailure) -> AiTurnState {
    AiTurnState::Failed { why }
}

#[tokio::test]
async fn whatever_a_provider_does_the_question_ends_and_can_be_asked_again() -> Result<()> {
    use AiTurnFailure as F;
    let stage = Stage::new().await?;
    for protocol in ["compatible", "claude"] {
        stage.speaks(protocol).await?;
        for (how, end) in [
            (Misbehaviour::Refuse(401), failed(F::KeyRefused)),
            (Misbehaviour::Refuse(402), failed(F::NoCredit)),
            (Misbehaviour::Refuse(404), failed(F::ModelUnknown)),
            (Misbehaviour::Refuse(413), failed(F::TooLong)),
            (Misbehaviour::Refuse(429), failed(F::Busy)),
            (Misbehaviour::Refuse(500), failed(F::Other)),
            (Misbehaviour::Nonsense, failed(F::BadAnswer)),
            (Misbehaviour::BreakOff, failed(F::NotReached)),
            (Misbehaviour::LongLine, failed(F::BadAnswer)),
        ] {
            stage.provider.misbehave(how.clone());
            let before = stage.provider.got().len();
            let now = stage.answered("rent due").await?;
            assert_eq!(now.turn.state, end, "{protocol} {how:?}");
            // Whoever asked decides whether it is worth another try. Chat completions are tried in an older way.
            let asked = stage.provider.got().len() - before;
            assert_eq!(asked, 1, "{protocol} {how:?}");

            stage.provider.misbehave(None);
            let again = json!({ "question": "rent due", "instead_of": now.turn.id });
            let again = stage.ask(again).await?.json::<zettel_api::AiTurnNow>()?;
            let again = stage.follow(again.turn.id).await?;
            assert_eq!(again.turn.state, AiTurnState::Done, "{protocol} {how:?}");
        }
        for (step, end, text) in [
            (
                Step::CutOff("Half of it".to_owned()),
                AiTurnState::CutOff,
                "Half of it",
            ),
            (Step::Decline, AiTurnState::Declined, ""),
        ] {
            stage.provider.script([step]);
            let now = stage.answered("rent due").await?;
            assert_eq!(
                (now.turn.state, words(&now)?.as_str()),
                (end, text),
                "{protocol}"
            );
        }
    }
    // What was asked again is not told to the model a second time.
    let sent = stage.sent().pop().context("nothing was sent")?;
    ensure!(sent.contains("Your page says"), "{sent}");
    stage.close().await
}

#[tokio::test]
async fn whoever_asked_can_stop_it_and_keeps_what_was_written() -> Result<()> {
    let stage = Stage::new().await?;
    stage
        .provider
        .script([say("The rent is due on the third, as far as I can see")]);
    stage.provider.misbehave(Misbehaviour::Pause);
    let turn = stage.begin("When is the rent due?").await?;
    let mut now = stage.read(turn, None).await?;
    while words(&now)?.is_empty() {
        now = stage.read(turn, Some(now.revision)).await?;
    }
    assert_eq!(now.turn.state, AiTurnState::Running);
    let so_far = words(&now)?;
    ensure!(
        "The rent is due on the third".starts_with(&so_far[..8]),
        "{so_far}"
    );

    // One at a time, also in another conversation of theirs.
    let another = stage.ask(json!({ "question": "And the deposit?" })).await?;
    assert_eq!(another.refused_as()?, (409, ApiErrorCode::Conflict));
    // Nobody else reads it or stops it.
    let stop = format!("{}/{}/stop", stage.turns(), turn.0);
    let read = format!("{}/{}", stage.turns(), turn.0);
    for (method, rest) in [(Method::POST, &stop), (Method::GET, &read)] {
        let owner = &stage.world.a.owner;
        let theirs = send(&stage.app, owner, method, &stage.uri(rest), Value::Null).await?;
        assert_eq!(theirs.refused_as()?, (404, ApiErrorCode::NotFound));
    }
    for _ in 0..2 {
        let stopped = stage.as_member(Method::POST, &stop, Value::Null).await?;
        assert_eq!(stopped.status, 204);
        let now = stage.read(turn, Some(AiRevision::MIN)).await?;
        assert_eq!(
            (now.turn.state, words(&now)?),
            (AiTurnState::Stopped, so_far.clone())
        );
    }
    stage.provider.misbehave(None);
    assert_eq!(
        stage.answered("rent due").await?.turn.state,
        AiTurnState::Done
    );
    stage.close().await
}

/// The rights of whoever asked are looked at again while a model writes.
#[tokio::test]
async fn an_agreement_that_is_taken_back_ends_what_is_being_written() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.misbehave(Misbehaviour::Pause);
    let turn = stage.begin("rent due").await?;
    until("the provider writes", async || {
        Ok(!stage.provider.got().is_empty())
    })
    .await?;
    let took = stage
        .as_member(Method::DELETE, "/assistant/agreement", Value::Null)
        .await?;
    assert_eq!(took.status, 204);
    let now = stage.follow(turn).await?;
    assert_eq!(now.turn.state, failed(AiTurnFailure::NotAgreed));
    let refused = stage.ask(json!({ "question": "And now?" })).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    assert_eq!(stage.provider.got().len(), 1);
    stage.close().await
}

#[tokio::test]
async fn a_conversation_that_is_deleted_takes_its_question_along() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.misbehave(Misbehaviour::Hang);
    let turn = stage.begin("rent due").await?;
    until("the provider is asked", async || {
        Ok(!stage.provider.got().is_empty())
    })
    .await?;
    // A browser that is opened now takes it up from the list.
    let list = "/assistant/conversations";
    let listed = async || {
        let listed = stage.as_member(Method::GET, list, Value::Null).await?;
        listed.json::<AiConversationList>()
    };
    let running = AiRunningTurn {
        conversation_id: stage.conversation,
        turn_id: turn,
    };
    assert_eq!(listed().await?.running, Some(running));
    let rest = format!("/assistant/conversations/{}", stage.conversation.0);
    let deleted = stage.as_member(Method::DELETE, &rest, Value::Null).await?;
    assert_eq!(deleted.status, 204);
    let rest = format!("{}/{}?seen=1", stage.turns(), turn.0);
    let gone = stage.as_member(Method::GET, &rest, Value::Null).await?;
    assert_eq!(gone.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(listed().await?.running, None);
    stage.close().await
}

/// Eight at the same moment, from several tabs. One is answered, and the others are told so.
#[tokio::test]
async fn of_several_questions_at_once_one_is_answered() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.hold();
    let ask = || stage.ask(json!({ "question": "rent due" }));
    let answers = tokio::join!(ask(), ask(), ask(), ask());
    let answers = [answers.0?, answers.1?, answers.2?, answers.3?];
    let begun: Vec<_> = answers.iter().filter(|it| it.status == 202).collect();
    assert_eq!(begun.len(), 1, "{answers:?}");
    for refused in answers.iter().filter(|it| it.status != 202) {
        assert_eq!(refused.refused_as()?, (409, ApiErrorCode::Conflict));
    }
    stage.provider.let_go_of_all();
    let turn = begun[0].json::<zettel_api::AiTurnNow>()?.turn.id;
    assert_eq!(stage.follow(turn).await?.turn.state, AiTurnState::Done);
    stage.close().await
}
