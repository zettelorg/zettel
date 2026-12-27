//! What surrounds the tools: who is let in, what every answer has, and what the log says.

use std::io;
use std::sync::Mutex;
use std::time::Duration;

use anyhow::{Context as _, Result};
use axum::http::{HeaderMap, Method, header};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use zettel_api::{ApiErrorCode, TokenScope};
use zettel_server::{Config, Mcp};
use zettel_test_support::fixtures::PageWorld;

use super::{Assistant, Told, message, post, trusted};
use crate::support::{App, SEC_FETCH_SITE};
use crate::tenancy::world;

const ID: &str = "x-request-id";

fn list() -> Value {
    message("tools/list", json!({}))
}

fn has_what_every_answer_has(headers: &HeaderMap) {
    assert_eq!(headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(headers["x-content-type-options"], "nosniff");
    assert!(headers.contains_key(header::CONTENT_SECURITY_POLICY));
    assert_eq!(headers.get_all(ID).iter().count(), 1);
}

#[tokio::test]
async fn only_a_token_lets_somebody_in() -> Result<()> {
    let (db, world, app) = world().await?;
    let owner = &world.a.owner;
    let good = world.a.api_token(&db, owner, TokenScope::Read).await?;
    let mut wrong = good.clone();
    wrong.replace_range(8..9, if &wrong[8..9] == "0" { "1" } else { "0" });
    let ended = world.a.api_token(&db, owner, TokenScope::Read).await?;
    let end = "UPDATE api_tokens SET created_at = now() - interval '9 days', expires_at = now()
                WHERE token_sha256 = sha256($1::text::bytea)";
    assert_eq!(db.run(end, &[&ended]).await?, 1);
    for sent in [None, Some(wrong), Some(ended), Some("ztl_pat_".to_owned())] {
        let mut call = post(&app, "", &list()).cookie(owner);
        call = call.header(SEC_FETCH_SITE, "same-origin");
        if let Some(sent) = &sent {
            call = call.header(header::AUTHORIZATION, format!("Bearer {sent}"));
        }
        let answer = call.send().await?;
        assert_eq!(
            answer.refused_as()?,
            (401, ApiErrorCode::Unauthenticated),
            "{sent:?}"
        );
        let how = &answer.headers[header::WWW_AUTHENTICATE];
        assert_eq!(how, "Bearer realm=\"zettel\"");
        has_what_every_answer_has(&answer.headers);
    }
    assert!(!Assistant::new(&app, good).tools().await?.is_empty());
    db.close().await
}

/// A browser says where a page is from. A program does not, and has the token.
#[tokio::test]
async fn no_page_of_another_site_gets_in() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Read)
        .await?;
    let from = |origin: &'static str| {
        let call = post(&app, "", &list()).header(header::ORIGIN, origin);
        call.header(header::AUTHORIZATION, format!("Bearer {token}"))
            .send()
    };
    assert_eq!(from("http://localhost:8080").await?.status, 200);
    for origin in [
        "https://evil.test",
        "http://localhost:5173",
        "http://localhost",
        "null",
    ] {
        let answer = from(origin).await?;
        assert_eq!(
            answer.refused_as()?,
            (403, ApiErrorCode::CrossOrigin),
            "{origin}"
        );
        has_what_every_answer_has(&answer.headers);
    }
    db.close().await
}

#[tokio::test]
async fn nothing_but_a_post_with_known_options_is_answered() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Read)
        .await?;
    let bearer = format!("Bearer {token}");
    for method in [Method::GET, Method::DELETE, Method::PUT] {
        let call = app.call_from_anywhere(method.clone(), "/api/mcp");
        let answer = call.header(header::AUTHORIZATION, &bearer).send().await?;
        assert_eq!(
            answer.refused_as()?,
            (405, ApiErrorCode::MethodNotAllowed),
            "{method}"
        );
        assert_eq!(answer.headers[header::ALLOW], "POST");
    }
    for options in [
        "?allow=share",
        "?tools=everything",
        "?tools=all&scope=admin",
    ] {
        let call = post(&app, options, &list());
        let answer = call.header(header::AUTHORIZATION, &bearer).send().await?;
        assert_eq!(
            answer.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{options}"
        );
    }
    // Clients look for this to learn how to sign in, and must not get the UI's page.
    for path in [
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-protected-resource/api/mcp",
        "/.well-known/oauth-authorization-server",
        "/api/mcp/",
    ] {
        let answer = app.get(path).await?;
        assert_eq!(
            answer.refused_as()?,
            (404, ApiErrorCode::UnknownRoute),
            "{path}"
        );
    }
    // By its length, and by what would become of it.
    for params in [
        json!({ "cursor": "x".repeat(3 << 20) }),
        json!({ "cursor": vec![Value::Null; 150_000] }),
    ] {
        let too_large = message("tools/list", params);
        let call = post(&app, "", &too_large).header(header::AUTHORIZATION, &bearer);
        let answer = call.send().await?;
        assert_eq!(answer.status, 413);
        has_what_every_answer_has(&answer.headers);
    }
    db.close().await
}

#[tokio::test]
async fn it_can_be_turned_off() -> Result<()> {
    let (db, world, _) = world().await?;
    let config = Config {
        mcp: Mcp::Off,
        ..Config::for_tests()
    };
    let app = App::with_config(&db, config);
    let token = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Read)
        .await?;
    let call = post(&app, "", &list()).header(header::AUTHORIZATION, format!("Bearer {token}"));
    assert_eq!(
        call.send().await?.refused_as()?,
        (404, ApiErrorCode::UnknownRoute)
    );
    assert_eq!(app.get("/api/info").await?.status, 200);
    db.close().await
}

/// A call is a request of its own, with all that a request from outside goes through. The log shows which
/// one it belongs to.
#[tokio::test]
async fn the_log_has_the_call_inside_of_the_request() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Read)
        .await?;
    let (reader, writer) = io::pipe()?;
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_writer(Mutex::new(writer))
        .with_ansi(false)
        .finish();
    let logging = tracing::subscriber::set_default(subscriber);
    // Reads while the test writes, which is more than a pipe holds.
    let reading = std::thread::spawn(move || io::read_to_string(reader));
    let call = message(
        "tools/call",
        json!({ "name": "list_groups", "arguments": {} }),
    );
    let call = post(&app, "", &call).header(header::AUTHORIZATION, format!("Bearer {token}"));
    let answer = call.send().await?;
    drop(logging);
    let log = reading.join().ok().context("the reader panicked")??;

    let outer = format!("id={}", answer.headers[ID].to_str()?);
    let inner = "path=\"/api/workspaces/";
    let line = log.lines().find(|line| line.contains(inner));
    let line = line.context("no line about the call inside")?;
    let ids: Vec<_> = line.matches("id=").collect();
    assert_eq!(ids.len(), 2, "{line}");
    let (outer_at, inner_at) = (line.find(&outer), line.find(inner));
    assert!(outer_at.is_some() && outer_at < inner_at, "{line}");
    assert!(!log.contains(&token), "the log has the token");
    db.close().await
}

/// Everything a client sends is as long as it likes, and none of that is written down.
#[tokio::test]
async fn no_client_fills_the_log() -> Result<()> {
    let (db, world, app) = world().await?;
    let owner = &world.a.owner;
    let token = world.a.api_token(&db, owner, TokenScope::Read).await?;
    let (reader, writer) = io::pipe()?;
    let subscriber = tracing_subscriber::fmt()
        .with_env_filter("info,rmcp=off")
        .with_writer(Mutex::new(writer))
        .with_ansi(false)
        .finish();
    let logging = tracing::subscriber::set_default(subscriber);
    let reading = std::thread::spawn(move || io::read_to_string(reader));
    let long = "x".repeat(50_000);
    let call = |name: &str, arguments: Value| json!({ "name": name, "arguments": arguments });
    for (method, params) in [
        ("tools/call", call(&long, json!({}))),
        ("tools/call", call("run_read_tool", call(&long, json!({})))),
        (
            "tools/call",
            call("get_page", json!({ &long: long, "page_id": long })),
        ),
        (&long, json!({})),
    ] {
        let call = post(&app, "", &message(method, params));
        call.header(header::AUTHORIZATION, format!("Bearer {token}"))
            .send()
            .await?;
    }
    drop(logging);
    let log = reading.join().ok().context("the reader panicked")??;
    assert!(log.len() < 5000, "{} bytes: {log:.500}", log.len());
    assert!(log.contains("tool=get_page code=\"bad_request\""), "{log}");
    db.close().await
}

/// A token for the whole workspace reads what a client has seen, and writes only with its owner's consent.
/// What it may do is said to the model, and by the list.
#[tokio::test]
async fn an_ai_client_without_consent_or_a_space_only_reads() -> Result<()> {
    let (db, world, app) = world().await?;
    let (a, owner) = (&world.a, &world.a.owner);
    let pages = PageWorld::create(&db, a).await?;
    let page = json!({ "parent": { "in": "space", "space_id": pages.team.id },
                       "order": { "to": "last" }, "title": "New", "icon": null });
    let silent = a.api_token(&db, owner, TokenScope::Admin).await?;
    let agreed = trusted(&db, a, owner, TokenScope::Write).await?;
    let confined = a
        .space_token(&db, owner, TokenScope::Write, pages.team.id)
        .await?;
    for (token, writes) in [(silent, false), (agreed, true), (confined, true)] {
        let assistant = Assistant::new(&app, &token);
        let offered = assistant.tools().await?;
        let is_offered = offered.iter().any(|tool| tool["name"] == "create_page");
        assert_eq!(is_offered, writes);
        let told = assistant.insist("create_page", page.clone()).await?;
        assert_eq!(told.code(), if writes { "done" } else { "forbidden" });
        let shared = json!({ "page_id": pages.root, "keep": "only_me" });
        let told = assistant.insist("restrict_page", shared).await?;
        assert_eq!(told.code(), "forbidden", "sharing takes more");
    }
    db.close().await
}

/// A call holds one of the few turns that an account has, and asks the application for more inside. If those
/// needed turns of their own, a handful of calls at once would wait for each other.
#[tokio::test]
async fn many_calls_at_once_wait_for_their_turn_and_not_for_themselves() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let token = trusted(&db, &world.a, &world.a.owner, TokenScope::Write).await?;
    let assistant = Assistant::new(&app, token);
    let ask = |assistant: Assistant| async move {
        // Four requests inside, two of them at the same time.
        assistant
            .call("get_page", json!({ "page_id": pages.child }))
            .await
    };
    // Some leave before they have their answer, and take no turn along.
    let mut leaving = JoinSet::new();
    for _ in 0..20 {
        leaving.spawn(tokio::time::timeout(
            Duration::from_millis(1),
            ask(assistant.clone()),
        ));
    }
    while leaving.join_next().await.is_some() {}
    // More than there are turns, and few enough for a slow machine: nobody waits longer than 5 seconds for one.
    let mut asking = JoinSet::new();
    for _ in 0..16 {
        asking.spawn(ask(assistant.clone()));
    }
    while let Some(told) = asking.join_next().await {
        assert_eq!(told??.code(), "done");
    }
    db.close().await
}

/// A token has 600 requests, and gets back 20 in a second. What a tool asks for inside is not counted, or
/// the limit would be reached in the middle of this.
#[tokio::test]
async fn a_call_counts_once() -> Result<()> {
    let (db, world, app) = world().await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let token = trusted(&db, &world.a, &world.a.owner, TokenScope::Write).await?;
    let assistant = Assistant::new(&app, token);
    for n in 0..250 {
        // The page itself, and the line about it: four requests.
        let told = assistant
            .call("get_page", json!({ "page_id": pages.root }))
            .await?;
        assert_eq!(told.code(), "done", "{n}");
    }
    db.close().await
}

/// The endpoint is around the application, and still behind the limits of an account and its tokens. A slow
/// machine may see some more go through.
#[tokio::test]
async fn the_limits_of_a_token_hold_here_as_well() -> Result<()> {
    let (db, world, app) = world().await?;
    let token = world
        .a
        .api_token(&db, &world.a.owner, TokenScope::Read)
        .await?;
    let bearer = format!("Bearer {token}");
    let mut let_through = 0;
    let refused = loop {
        let call = post(&app, "", &message("server/discover", json!({})));
        let answer = call.header(header::AUTHORIZATION, &bearer).send().await?;
        if answer.status != 200 {
            break answer;
        }
        let_through += 1;
        assert!(let_through < 5000, "there is no limit");
    };
    assert_eq!(refused.refused_as()?, (429, ApiErrorCode::RateLimited));
    assert!(refused.headers.contains_key(header::RETRY_AFTER));
    has_what_every_answer_has(&refused.headers);
    assert!(let_through >= 600, "{let_through}");
    db.close().await
}

/// The line is what the page that comes out of it says as well.
#[tokio::test]
async fn a_page_is_made_and_changed_with_the_line_that_was_read() -> Result<()> {
    let (db, world, app) = world().await?;
    let a = &world.a;
    let pages = PageWorld::create(&db, a).await?;
    let token = a
        .space_token(&db, &a.owner, TokenScope::Write, pages.team.id)
        .await?;
    let assistant = Assistant::new(&app, token);
    let root = assistant
        .call("get_page", json!({ "page_id": pages.root }))
        .await?
        .done()?;
    // The owner, the admin, the member and the owner of both workspaces.
    assert_eq!(root["destination"], "Read by 4 people: General / Plan");
    let new = json!({ "parent": { "in": "page", "page_id": pages.root }, "order": { "to": "last" },
                      "title": "Holiday", "icon": null, "destination": root["destination"] });
    let made = assistant.call("create_page", new).await?.done()?;
    assert_eq!(
        made["destination"],
        "Read by 4 people: General / Plan / Holiday"
    );
    let rename = json!({ "page_id": made["node"]["id"], "destination": made["destination"],
                         "body": { "edit": "set_title", "title": "Holidays" } });
    let renamed = assistant
        .call("change_page", rename.clone())
        .await?
        .done()?;
    assert_eq!(renamed["node"]["title"], "Holidays");
    // The page has another name now, so the line is another one.
    let told = assistant.call("change_page", rename).await?;
    assert_eq!(told.code(), "destination_changed");
    let Told::Refused(error) = told else {
        anyhow::bail!("not refused");
    };
    assert_eq!(
        error["destination"],
        "Read by 4 people: General / Plan / Holidays"
    );
    db.close().await
}
