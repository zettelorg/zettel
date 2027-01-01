//! What is asked of the assistant goes on after its answer, and whoever looks at the tables waits until that is over. So
//! the server says that it is at work from the answer on until the last row is stored, whatever holds that back.

use anyhow::{Context as _, Result, ensure};
use axum::http::Method;
use serde_json::json;
use zettel_ai_mock::MODEL;
use zettel_test_support::until;

use super::CONNECTIONS;
use super::questions::Stage;
use crate::support::Answer;
use crate::tenancy::send;

const HELD: &str = "CREATE FUNCTION held() RETURNS trigger LANGUAGE plpgsql AS $$
                     BEGIN PERFORM wait_at_door(); RETURN NEW; END $$";
/// Holds the statement by which a call takes its part of the day.
const TAKES: &str =
    "CREATE TRIGGER held BEFORE INSERT ON ai_usage FOR EACH ROW EXECUTE FUNCTION held()";
/// Holds the one that puts right what it took.
const SETTLES: &str = "CREATE TRIGGER held BEFORE UPDATE ON ai_usage FOR EACH ROW
                       WHEN (NEW.counted < OLD.counted) EXECUTE FUNCTION held()";
/// Holds what a check has learned of a model.
const LEARNS: &str =
    "CREATE TRIGGER held BEFORE INSERT OR UPDATE ON ai_models FOR EACH ROW EXECUTE FUNCTION held()";

/// Asks for something while `held` holds back what comes of it, and looks whether the server says so.
async fn is_at_work_until_it_is_stored(
    held: &'static str,
    asks: impl AsyncFn(&Stage) -> Result<Answer>,
) -> Result<()> {
    let stage = Stage::new().await?;
    stage.db.install_door().await?;
    stage.db.run(HELD, &[]).await?;
    stage.db.run(held, &[]).await?;
    stage.db.shut_door().await?;
    ensure!(!stage.app.is_assistant_at_work(), "nobody has asked");
    let answer = asks(&stage).await?;
    ensure!(answer.status.is_success(), "{answer:?}");
    ensure!(stage.app.is_assistant_at_work(), "right after the answer");
    stage.db.until_at_door(1).await?;
    ensure!(stage.app.is_assistant_at_work(), "while it is stored");
    stage.db.open_door().await?;
    let over = async || Ok(!stage.app.is_assistant_at_work());
    until("the assistant is at work no more", over).await?;
    let sql = "SELECT 'is taken' FROM ai_usage WHERE counted <> input_tokens + output_tokens";
    assert!(stage.db.texts(sql, &[]).await?.is_empty());
    stage.close().await
}

async fn help(stage: &Stage) -> Result<Answer> {
    let text = json!([{ "type": "text", "text": "Teh plan", "marks": [] }]);
    let block = json!({ "id": "a", "indent": 0, "content": { "type": "paragraph", "text": text } });
    let rest = format!("/pages/{}/text-help", stage.pages.root.0);
    let body = json!({ "task": "correct", "blocks": [block] });
    stage.as_member(Method::POST, &rest, body).await
}

async fn question(stage: &Stage) -> Result<Answer> {
    let body = json!({ "question": "When is the rent due?" });
    stage.as_member(Method::POST, &stage.turns(), body).await
}

async fn check(stage: &Stage) -> Result<Answer> {
    let ids = stage
        .db
        .texts("SELECT id::text FROM ai_connections", &[])
        .await?;
    let id = ids.into_iter().flatten().next().context("no connection")?;
    let uri = format!("{CONNECTIONS}/{id}/check");
    let body = json!({ "model": MODEL });
    send(
        &stage.app,
        &stage.world.instance_admin,
        Method::POST,
        &uri,
        body,
    )
    .await
}

#[tokio::test]
async fn help_with_a_text_is_at_work_until_its_use_is_settled() -> Result<()> {
    is_at_work_until_it_is_stored(TAKES, help).await?;
    is_at_work_until_it_is_stored(SETTLES, help).await
}

#[tokio::test]
async fn a_question_is_at_work_until_its_use_is_settled() -> Result<()> {
    is_at_work_until_it_is_stored(TAKES, question).await?;
    is_at_work_until_it_is_stored(SETTLES, question).await
}

#[tokio::test]
async fn a_check_is_at_work_until_what_it_learned_is_stored() -> Result<()> {
    is_at_work_until_it_is_stored(LEARNS, check).await
}
