//! Nothing goes to a provider unless somebody asks who has agreed, in a workspace that has the assistant, on a server
//! where AI is turned on, within the limits of the day.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{AiConversationId, AiOff, AiStanding, ApiErrorCode, Me, Offered, SessionState};
use zettel_server::{Ai, Config};
use zettel_test_support::fixtures::AssistantWorld;

use super::Stage;
use crate::support::{App, config};
use crate::tenancy::{send, uri};

const FORBIDDEN: (u16, ApiErrorCode) = (403, ApiErrorCode::Forbidden);

/// What the assistant is for the member.
async fn standing(stage: &Stage) -> Result<AiStanding> {
    stage
        .as_member(Method::GET, "/assistant", Value::Null)
        .await?
        .json()
}

#[tokio::test]
async fn nothing_is_sent_for_whoever_has_not_agreed_or_has_no_assistant() -> Result<()> {
    let stage = Stage::new().await?;
    let owner = &stage.world.a.owner;
    let workspace = stage.world.a.id.0.to_string();
    let question = json!({ "question": "rent due" });

    // Opening the panel sends nothing: the standing, the list and an old conversation are all of this server.
    for rest in ["/assistant", "/assistant/conversations"] {
        stage.as_member(Method::GET, rest, Value::Null).await?;
    }
    // The owner has agreed to another address, and so has the member once the connection has moved.
    let moved = "UPDATE ai_connections SET origin = 'http://127.0.0.1:9', address = 'http://127.0.0.1:9/v1'";
    ensure!(stage.db.run(moved, &[]).await? == 1, "no connection");
    let refused = stage.ask(question.clone()).await?;
    assert_eq!(refused.refused_as()?, FORBIDDEN);
    let back = "UPDATE ai_connections SET origin = $1, address = $1 || '/v1'";
    stage.db.run(back, &[&stage.provider.origin()]).await?;
    let forget = "DELETE FROM ai_agreements WHERE user_id = $1::uuid";
    stage.db.run(forget, &[&owner.id.0.to_string()]).await?;
    let theirs: AiConversationId = stage.talk(owner).await?;
    let turns = stage.uri(&format!("/assistant/conversations/{}/turns", theirs.0));
    let refused = send(&stage.app, owner, Method::POST, &turns, question.clone()).await?;
    assert_eq!(refused.refused_as()?, FORBIDDEN);

    for (sql, why) in [
        (
            "DELETE FROM ai_workspaces WHERE workspace_id = $1::uuid",
            AiOff::NotChosen,
        ),
        (
            "DELETE FROM ai_connection_workspaces WHERE workspace_id = $1::uuid",
            AiOff::NotOffered,
        ),
    ] {
        ensure!(stage.db.run(sql, &[&workspace]).await? > 0, "{sql}");
        let refused = stage.ask(question.clone()).await?;
        assert_eq!(refused.refused_as()?, FORBIDDEN, "{why:?}");
        assert_eq!(standing(&stage).await?, AiStanding::Off { why });
    }
    assert!(stage.provider.got().is_empty());
    stage.close().await
}

/// The whole server without AI: what was set up and asked is kept, and nothing goes anywhere.
#[tokio::test]
async fn one_switch_turns_all_of_it_off() -> Result<()> {
    let stage = Stage::new().await?;
    let app = App::with_config(
        &stage.db,
        Config {
            ai: Ai::Off,
            ..config()
        },
    );
    let (a, root) = (&stage.world.a, &stage.world.instance_admin);
    let member = &a.member;
    let turns = uri(a, &stage.turns());
    let refused = send(
        &app,
        member,
        Method::POST,
        &turns,
        json!({ "question": "Rent?" }),
    )
    .await?;
    assert_eq!(refused.refused_as()?, FORBIDDEN);
    ensure!(
        refused.error()?.message.contains("ZETTEL_AI"),
        "{refused:?}"
    );
    let on = send(
        &app,
        member,
        Method::GET,
        &uri(a, "/assistant"),
        Value::Null,
    )
    .await?;
    let why = AiOff::OnServer;
    assert_eq!(on.json::<AiStanding>()?, AiStanding::Off { why });

    let connection = "SELECT id::text FROM ai_connections";
    let connection = stage.db.texts(connection, &[]).await?.pop().flatten();
    let connection = connection.context("no connection")?;
    let connections = "/api/admin/assistant/connections";
    let input = json!({
        "name": "Another", "provider": "compatible", "address": stage.provider.address(),
        "key": { "change": "none" }, "models": ["one"], "reach": { "to": "made_by_admins" },
        "person_daily_tokens": 1000, "workspace_daily_tokens": 1000,
    });
    let choice =
        json!({ "choice": { "connection_id": connection, "model": AssistantWorld::MODEL } });
    for (actor, method, path, body) in [
        (root, Method::POST, connections.to_owned(), input.clone()),
        (
            root,
            Method::PUT,
            format!("{connections}/{connection}"),
            input,
        ),
        (
            root,
            Method::POST,
            format!("{connections}/{connection}/check"),
            json!({ "model": null }),
        ),
        (&a.owner, Method::PUT, uri(a, "/assistant/settings"), choice),
        (
            member,
            Method::PUT,
            uri(a, "/assistant/agreement"),
            json!({ "origin": stage.provider.origin() }),
        ),
    ] {
        let refused = send(&app, actor, method, &path, body).await?;
        assert_eq!(refused.refused_as()?, FORBIDDEN, "{path}");
    }
    // No AI client gets in either, and the app is told so that it shows nothing of all this.
    let mcp = app.call(Method::POST, "/api/mcp").undescribed().await?;
    assert_eq!(mcp.refused_as()?, (404, ApiErrorCode::UnknownRoute));
    ensure!(mcp.error()?.message.contains("ZETTEL_AI=off"), "{mcp:?}");
    let session = send(&app, member, Method::GET, "/api/session", Value::Null).await?;
    let SessionState::Authenticated { me: Me { ai, .. } } = session.json()? else {
        anyhow::bail!("not signed in");
    };
    assert_eq!(ai, Offered::Off);

    // What was there is still there to read, to take back and to take away.
    for (actor, method, path) in [
        (member, Method::GET, uri(a, "/assistant/conversations")),
        (member, Method::DELETE, uri(a, "/assistant/agreement")),
        (root, Method::GET, "/api/admin/assistant".to_owned()),
        (root, Method::DELETE, format!("{connections}/{connection}")),
    ] {
        let answer = send(&app, actor, method, &path, Value::Null).await?;
        ensure!(answer.status.is_success(), "{path}: {answer:?}");
    }
    assert!(stage.provider.got().is_empty());
    stage.close().await
}

#[tokio::test]
async fn a_day_that_is_used_up_says_when_there_is_more_and_sends_nothing() -> Result<()> {
    let stage = Stage::new().await?;
    let limit = "UPDATE ai_connections SET person_daily_tokens = 100000";
    stage.db.run(limit, &[]).await?;
    let used = "INSERT INTO ai_usage (workspace_id, user_id, connection_id, day, counted)
                SELECT $1::uuid, $2::uuid, id, (now() AT TIME ZONE 'UTC')::date, $3::bigint FROM ai_connections";
    let member = stage.world.a.member.id.0.to_string();
    let workspace = stage.world.a.id.0.to_string();
    // Something is left, and not enough for a call with the longest answer that it could have.
    stage.db.run(used, &[&workspace, &member, "95000"]).await?;
    let now = stage.answered("rent due").await?;
    ensure!(
        matches!(now.turn.state, zettel_api::AiTurnState::OverLimit { .. }),
        "{now:?}"
    );
    stage
        .db
        .run("UPDATE ai_usage SET counted = 100000", &[])
        .await?;
    let refused = stage.ask(json!({ "question": "rent due" })).await?;
    assert_eq!(refused.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(refused.error()?.code, ApiErrorCode::RateLimited);
    let wait: u64 = refused.headers["retry-after"].to_str()?.parse()?;
    assert!((1..=86_400).contains(&wait), "{wait}");
    assert!(stage.provider.got().is_empty());
    stage.close().await
}
