//! A question that is stored as `running` is answered by this server, or by nobody. Which of the two it is, is said right at
//! every moment: also right after it was stored, when the server has not heard yet that it is.

use anyhow::{Result, ensure};
use axum::http::Method;
use serde_json::{Value, json};
use zettel_ai_mock::Misbehaviour;
use zettel_api::{
    AiConversationList, AiRunningTurn, AiTurnId, AiTurnNow, AiTurnState, ApiErrorCode,
};

use super::Stage;

const HELD: &str = "CREATE FUNCTION held() RETURNS trigger LANGUAGE plpgsql AS $$
                     BEGIN PERFORM wait_at_door(); RETURN NULL; END $$";
/// Holds a question in its `COMMIT`.
const COMMITS: &str = "CREATE CONSTRAINT TRIGGER held AFTER INSERT ON ai_turns
                       DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION held()";

/// A question of the member that a server has stored without ever hearing of it.
const NOBODYS: &str = "INSERT INTO ai_turns (workspace_id, id, conversation_id, question, connection_id, origin, agreed_at, model)
     SELECT workspace_id, $1::uuid, conversation_id, question, connection_id, origin, agreed_at, model
       FROM ai_turns ORDER BY id DESC LIMIT 1";

/// Somebody looks at it from before its `COMMIT` on, in another tab, and asks something else there. So they see it as soon as
/// it is stored, and its server may not know yet that it is.
///
/// That moment is over sooner than most requests: nothing can be held at a door in it, as the server asks the database for
/// nothing then. So this seldom meets it, and `a_question_is_here_from_before_it_is_stored_until_its_end_is` holds it.
#[tokio::test]
async fn a_question_that_has_just_begun_is_not_taken_for_one_that_nobody_answers() -> Result<()> {
    let stage = Stage::new().await?;
    stage.db.install_door().await?;
    stage.db.run(HELD, &[]).await?;
    stage.db.run(COMMITS, &[]).await?;
    stage.provider.misbehave(Misbehaviour::Pause);
    // Which of the two hears first is up to the machine.
    for _ in 0..20 {
        stage.db.shut_door().await?;
        let other_tab = async {
            stage.db.until_at_door(1).await?;
            ensure!(stage.running().await?.is_none(), "it is not stored yet");
            let (seen, ()) = tokio::try_join!(stage.looks_at_once(), stage.db.open_door())?;
            let next = stage.ask(json!({ "question": "And the deposit?" })).await?;
            anyhow::Ok((seen, next))
        };
        let (begun, (seen, next)) =
            tokio::try_join!(stage.begin("When is the rent due?"), other_tab)?;
        assert_eq!(
            (seen.turn.id, seen.turn.state),
            (begun, AiTurnState::Running)
        );
        assert_eq!(next.refused_as()?, (409, ApiErrorCode::Conflict));
        let stop = format!("{}/{}/stop", stage.turns(), begun.0);
        let stopped = stage.as_member(Method::POST, &stop, Value::Null).await?;
        ensure!(stopped.status == 204, "{stopped:?}");
    }
    stage.close().await
}

impl Stage {
    async fn running(&self) -> Result<Option<AiRunningTurn>> {
        let list = self.as_member(Method::GET, "/assistant/conversations", Value::Null);
        Ok(list.await?.json::<AiConversationList>()?.running)
    }

    /// Asks for the question that runs until there is one, without a pause, and reads it.
    async fn looks_at_once(&self) -> Result<AiTurnNow> {
        loop {
            if let Some(running) = self.running().await? {
                return self.read(running.turn_id, None).await;
            }
        }
    }
}

#[tokio::test]
async fn a_question_that_nobody_answers_ends_when_its_person_looks_at_it_or_asks_the_next()
-> Result<()> {
    let stage = Stage::new().await?;
    stage.answered("rent due").await?;
    let nobodys = async || {
        let id = AiTurnId::generate();
        let stored = stage.db.run(NOBODYS, &[&id.0.to_string()]).await?;
        ensure!(stored == 1, "there is none to copy");
        anyhow::Ok(id)
    };
    let looked_at = nobodys().await?;
    let now = stage.read(looked_at, None).await?;
    assert_eq!(now.turn.state, AiTurnState::Interrupted);
    assert_eq!(
        stage.answered("rent due").await?.turn.state,
        AiTurnState::Done
    );

    let before = nobodys().await?;
    let next = stage.ask(json!({ "question": "rent due" })).await?;
    let next = next.json::<AiTurnNow>()?.turn.id;
    assert_eq!(stage.follow(next).await?.turn.state, AiTurnState::Done);
    let before = stage.read(before, None).await?;
    assert_eq!(before.turn.state, AiTurnState::Interrupted);
    stage.close().await
}
