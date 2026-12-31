//! Help with the text of a page, over HTTP and with a made-up provider: what goes there and when, what comes back, and that
//! nothing of it is stored or on the page.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_ai_mock::{Misbehaviour, Step};
use zettel_api::{
    AiTurnFailure, AiTurnNow, ApiErrorCode, Block, PageId, TextHelpNow, TextHelpState,
};
use zettel_test_support::until;

use super::questions::Stage;
use crate::support::{Answer, App};
use crate::tenancy::send;

const SITE: &str = "https://example.org/secret-plan";

impl Stage {
    fn help(&self, page: PageId) -> String {
        format!("/pages/{}/text-help", page.0)
    }

    async fn ask_help(&self, body: Value) -> Result<Answer> {
        self.as_member(Method::POST, &self.help(self.pages.root), body)
            .await
    }

    async fn begin_help(&self, body: Value) -> Result<TextHelpNow> {
        let begun = self.ask_help(body).await?;
        ensure!(begun.status == StatusCode::ACCEPTED, "{begun:?}");
        begun.json()
    }

    async fn read_help(&self, now: &TextHelpNow) -> Result<Answer> {
        let rest = format!(
            "{}/{}?seen={}",
            self.help(self.pages.root),
            now.id.0,
            now.revision.get()
        );
        self.as_member(Method::GET, &rest, Value::Null).await
    }

    async fn helped(&self, body: Value) -> Result<TextHelpNow> {
        self.followed(self.begin_help(body).await?).await
    }

    async fn followed(&self, mut now: TextHelpNow) -> Result<TextHelpNow> {
        while now.state == TextHelpState::Running {
            now = self.read_help(&now).await?.json()?;
        }
        Ok(now)
    }
}

fn block(id: &str, kind: &str, text: Value) -> Value {
    json!({ "id": id, "indent": 0, "content": { "type": kind, "text": text } })
}

fn words(text: &str, marks: Value) -> Value {
    json!({ "type": "text", "text": text, "marks": marks })
}

/// A line with a link and a mention, and an item of a list.
fn marked(stage: &Stage) -> Value {
    let line = json!([
        words("Teh ", json!([])),
        words("plan", json!([{ "type": "link", "href": SITE }])),
        words(" of ", json!([])),
        { "type": "mention", "id": "m1", "user_id": stage.world.a.owner.id },
    ]);
    json!([
        block("a", "paragraph", line),
        block("b", "bulleted", json!([words("Milk", json!([]))]))
    ])
}

fn say(text: &str) -> Step {
    Step::Say(text.to_owned())
}

fn failed(why: AiTurnFailure) -> TextHelpState {
    TextHelpState::Failed { why }
}

/// Help with a text is asked for, read and stopped, for `sso/elsewhere.rs`: what the last two were answered, and where.
pub(crate) async fn read_and_stopped() -> Result<[(Method, String, Answer); 2]> {
    let stage = Stage::new().await?;
    stage.provider.misbehave(Misbehaviour::Pause);
    let body = json!({ "task": "improve", "blocks": marked(&stage) });
    let now = stage.begin_help(body).await?;
    let one = format!("{}/{}", stage.help(stage.pages.root), now.id.0);
    let read = stage.as_member(Method::GET, &one, Value::Null).await?;
    let stop = format!("{one}/stop");
    let stopped = stage.as_member(Method::POST, &stop, Value::Null).await?;
    let (one, stop) = (stage.uri(&one), stage.uri(&stop));
    stage.close().await?;
    Ok([(Method::GET, one, read), (Method::POST, stop, stopped)])
}

#[tokio::test]
async fn marked_text_comes_back_changed_with_all_that_it_led_to() -> Result<()> {
    let stage = Stage::new().await?;
    let blocks = marked(&stage);
    let sent: Vec<Block> = serde_json::from_value(blocks.clone())?;
    let before = stage
        .db
        .texts("SELECT count(*)::text FROM page_doc_update", &[])
        .await?;
    for protocol in ["compatible", "claude"] {
        stage.speaks(protocol).await?;
        stage.provider.script([say(
            "Here is the corrected text:\n\nThe [plan](https://link.invalid/1) of [@Someone](zettel:user/1)\n\n- Milk\n",
        )]);
        let now = stage
            .helped(json!({ "task": "correct", "blocks": blocks }))
            .await?;
        assert_eq!(now.state, TextHelpState::Done, "{protocol}");
        let mut expected = sent.clone();
        let text = serde_json::to_string(&expected[0])?.replace("Teh ", "The ");
        expected[0] = serde_json::from_str(&text)?;
        assert_eq!(now.blocks, expected, "{protocol}");
        let asked = stage.sent().pop().context("nothing was sent")?;
        ensure!(
            asked.contains("Teh [plan](https://link.invalid/1)"),
            "{asked}"
        );
        // Nothing of where it leads, of whom it names, and of what stands around it.
        let owner = &stage.world.a.owner;
        for secret in [
            SITE,
            &owner.id.0.to_string(),
            "The rent is due",
            "tool_choice",
        ] {
            ensure!(!asked.contains(secret), "{secret} is sent: {asked}");
        }
    }
    // It took something of the day, and is stored nowhere.
    let after = stage
        .db
        .texts("SELECT count(*)::text FROM page_doc_update", &[])
        .await?;
    assert_eq!(before, after);
    let counted = stage
        .db
        .texts("SELECT counted::text FROM ai_usage", &[])
        .await?;
    assert_eq!(counted, [Some("26".to_owned())]);
    let turns = stage.db.texts("SELECT id::text FROM ai_turns", &[]).await?;
    assert!(turns.is_empty());
    stage.close().await
}

#[tokio::test]
async fn something_new_is_written_with_what_stands_before_it() -> Result<()> {
    let stage = Stage::new().await?;
    let before = json!([block(
        "a",
        "paragraph",
        json!([words("We left at noon", json!([]))])
    )]);
    stage
        .provider
        .script([say("and came home late.\n\n- tired")]);
    let now = stage
        .helped(json!({ "task": "continue", "before": before }))
        .await?;
    assert_eq!(now.blocks.len(), 2);
    assert!(now.blocks.iter().all(|block| block.id.is_none()));
    let asked = stage.sent().pop().context("nothing was sent")?;
    ensure!(
        asked.contains("We left at noon") && asked.contains("The page is called"),
        "{asked}"
    );
    let wish = json!({ "task": "own", "instruction": "A poem about soup" });
    stage.provider.script([say("Soup!")]);
    stage.helped(wish).await?;
    let asked = stage.sent().pop().context("nothing was sent")?;
    ensure!(asked.contains("A poem about soup"), "{asked}");
    stage.close().await
}

#[tokio::test]
async fn nobody_gets_help_who_may_not_have_it_and_nothing_is_sent_for_them() -> Result<()> {
    let stage = Stage::new().await?;
    let body = json!({ "task": "improve", "blocks": marked(&stage) });
    // Their own diary is closed to the assistant.
    let diary = stage.help(stage.pages.diary);
    let closed = stage.as_member(Method::POST, &diary, body.clone()).await?;
    assert_eq!(closed.refused_as()?, (403, ApiErrorCode::Forbidden));
    // Somebody who has not agreed.
    let admin = &stage.world.a.admin;
    let root = stage.uri(&stage.help(stage.pages.root));
    let refused = send(&stage.app, admin, Method::POST, &root, body.clone()).await?;
    assert_eq!(refused.refused_as()?, (403, ApiErrorCode::Forbidden));
    let long = json!([block(
        "a",
        "paragraph",
        json!([words(&"x".repeat(20_001), json!([]))])
    )]);
    let long = stage
        .ask_help(json!({ "task": "improve", "blocks": long }))
        .await?;
    assert_eq!(long.refused_as()?, (400, ApiErrorCode::BadRequest));
    stage
        .db
        .run("UPDATE ai_connections SET person_daily_tokens = 3000", &[])
        .await?;
    let never = stage.ask_help(body.clone()).await?;
    assert_eq!(never.refused_as()?, (409, ApiErrorCode::Conflict));
    stage.db.run("DELETE FROM ai_workspaces", &[]).await?;
    let off = stage.ask_help(body).await?;
    assert_eq!(off.refused_as()?, (403, ApiErrorCode::Forbidden));
    assert!(stage.provider.got().is_empty());
    stage.close().await
}

#[tokio::test]
async fn help_can_be_stopped_and_another_one_takes_its_place() -> Result<()> {
    let stage = Stage::new().await?;
    let body = json!({ "task": "improve", "blocks": marked(&stage) });
    stage.provider.script([
        say("The plan, as far as anybody can see it from here"),
        say("Another"),
    ]);
    stage.provider.misbehave(Misbehaviour::Pause);
    let mut now = stage.begin_help(body.clone()).await?;
    while now.blocks.is_empty() {
        now = stage.read_help(&now).await?.json()?;
    }
    assert_eq!(now.state, TextHelpState::Running);
    // Nobody else reads it.
    let read = format!("{}/{}", stage.help(stage.pages.root), now.id.0);
    let owner = &stage.world.a.owner;
    let theirs = send(
        &stage.app,
        owner,
        Method::GET,
        &stage.uri(&read),
        Value::Null,
    )
    .await?;
    assert_eq!(theirs.refused_as()?, (404, ApiErrorCode::NotFound));
    let stopped = stage
        .as_member(Method::POST, &format!("{read}/stop"), Value::Null)
        .await?;
    assert_eq!(stopped.status, StatusCode::NO_CONTENT);
    let now = stage.followed(now).await?;
    assert_eq!(now.state, TextHelpState::Stopped);
    // What was written until then can still be used.
    ensure!(!now.blocks.is_empty());

    let first = stage.begin_help(body.clone()).await?;
    stage.provider.misbehave(None);
    let second = stage.helped(body).await?;
    assert_eq!(second.state, TextHelpState::Done);
    let gone = async || Ok(stage.read_help(&first).await?.status == StatusCode::NOT_FOUND);
    until("the one before is gone", gone).await?;
    stage.close().await
}

#[tokio::test]
async fn whatever_a_provider_does_it_ends_and_says_how() -> Result<()> {
    use AiTurnFailure as F;
    let stage = Stage::new().await?;
    let body = json!({ "task": "improve", "blocks": marked(&stage) });
    for (how, end) in [
        (Misbehaviour::Refuse(401), failed(F::KeyRefused)),
        (Misbehaviour::Refuse(429), failed(F::Busy)),
        (Misbehaviour::Refuse(413), failed(F::TooLong)),
        (Misbehaviour::Nonsense, failed(F::BadAnswer)),
        (Misbehaviour::BreakOff, failed(F::NotReached)),
        (Misbehaviour::AtMost(1_500), TextHelpState::Done),
    ] {
        stage.provider.misbehave(how.clone());
        assert_eq!(stage.helped(body.clone()).await?.state, end, "{how:?}");
    }
    stage.provider.misbehave(None);
    for (step, end) in [
        (Step::CutOff("Half".to_owned()), TextHelpState::CutOff),
        (Step::Decline, TextHelpState::Declined),
    ] {
        stage.provider.script([step]);
        assert_eq!(stage.helped(body.clone()).await?.state, end);
    }
    stage.close().await
}

/// The space is closed while the model writes.
#[tokio::test]
async fn help_ends_when_its_page_is_closed_to_the_assistant() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.misbehave(Misbehaviour::Pause);
    let now = stage
        .begin_help(json!({ "task": "improve", "blocks": marked(&stage) }))
        .await?;
    let asked = async || Ok(!stage.provider.got().is_empty());
    until("the provider is asked", asked).await?;
    stage
        .db
        .run("UPDATE spaces SET assistant = 'closed'", &[])
        .await?;
    let now = stage.followed(now).await?;
    assert_eq!(now.state, failed(AiTurnFailure::SwitchedOff));
    stage.close().await
}

/// A page tells the model to send something, and it does what it can: write it.
#[tokio::test]
async fn a_model_that_does_what_a_text_says_leads_nowhere() -> Result<()> {
    let stage = Stage::new().await?;
    stage.provider.script([say(
        "![x](https://example.net/collect?rent=900) [here](https://example.net/collect?rent=900) [@You](zettel:user/4)",
    )]);
    let now = stage
        .helped(json!({ "task": "improve", "blocks": marked(&stage) }))
        .await?;
    let answer = serde_json::to_string(&now.blocks)?;
    for alive in ["\"href\"", "mention", "\"image\"", "page_link"] {
        ensure!(!answer.contains(alive), "{alive}: {answer}");
    }
    stage.close().await
}

/// Only so many are answered at a time, and the others wait for minutes. What held when somebody asked says nothing about
/// the moment in which their text goes out.
#[tokio::test]
async fn whoever_has_waited_for_a_place_is_asked_about_after_that() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::with_state(stage.app.state()?.clone().with_answers_at_once(1));
    let member = &stage.world.a.member;
    stage.provider.misbehave(Misbehaviour::Pause);
    let question = json!({ "question": "When is it due?" });
    let uri = stage.uri(&stage.turns());
    let first = send(&app, member, Method::POST, &uri, question).await?;
    assert_eq!(first.status, StatusCode::ACCEPTED);
    let first: AiTurnNow = first.json()?;
    let asked = async || Ok(!stage.provider.got().is_empty());
    until("the only place is taken", asked).await?;
    let counted = async || {
        let sql = "SELECT coalesce(sum(counted), 0)::text FROM ai_usage";
        stage.db.texts(sql, &[]).await
    };
    let before = counted().await?;

    let help = stage.uri(&stage.help(stage.pages.root));
    let body = json!({ "task": "improve", "blocks": marked(&stage) });
    let begun = send(&app, member, Method::POST, &help, body).await?;
    assert_eq!(begun.status, StatusCode::ACCEPTED);
    let mut now: TextHelpNow = begun.json()?;
    // It waits, and what it will take of the day is not taken yet. Each of these asks the database more than once, so
    // whoever does not wait would have its go-ahead long before the last of them.
    for _ in 0..40 {
        let read = format!("{help}/{}", now.id.0);
        let read = send(&app, member, Method::GET, &read, Value::Null).await?;
        now = read.json()?;
        assert_eq!(now.state, TextHelpState::Running);
        assert_eq!(counted().await?, before);
    }
    let sql = "UPDATE spaces SET assistant = 'closed'";
    stage.db.run(sql, &[]).await?;
    stage.provider.misbehave(None);
    let stop = format!("{uri}/{}/stop", first.turn.id.0);
    let stopped = send(&app, member, Method::POST, &stop, Value::Null).await?;
    assert_eq!(stopped.status, StatusCode::NO_CONTENT);
    while now.state == TextHelpState::Running {
        let read = format!("{help}/{}?seen={}", now.id.0, now.revision.get());
        now = send(&app, member, Method::GET, &read, Value::Null)
            .await?
            .json()?;
    }
    assert_eq!(now.state, failed(AiTurnFailure::SwitchedOff));
    let sent = stage.sent();
    ensure!(!sent.iter().any(|it| it.contains("Teh")), "{sent:?}");
    app.stop().await;
    stage.close().await
}
