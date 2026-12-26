//! `ztl mcp`, with a client on one side and an endpoint on the other.

use std::sync::Arc;
use std::time::Duration;

use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde_json::{Value, json};
use tokio::sync::Notify;

use crate::support::{Fake, Home, Seen, error, json, token};

/// Answers a request with what it asked for, and a notification with nothing.
fn echo(request: &Seen) -> Response {
    let message: Value = serde_json::from_str(&request.body).unwrap();
    let Some(id) = message.get("id") else {
        return StatusCode::ACCEPTED.into_response();
    };
    let result = match message["method"].as_str() {
        Some("initialize") => json!({ "protocolVersion": "2025-06-18", "capabilities": {} }),
        _ => json!({ "asked": message["params"] }),
    };
    json(
        200,
        &json!({ "jsonrpc": "2.0", "id": id, "result": result }).to_string(),
    )
}

fn read(line: &str) -> Value {
    serde_json::from_str(line).unwrap()
}

fn call(id: impl Into<Value>, name: &str) -> String {
    let id = id.into();
    json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call", "params": { "name": name } })
        .to_string()
}

#[tokio::test]
async fn an_older_client_agrees_on_a_version_first() {
    let server = Fake::start(|request, _| echo(request)).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    let asked = json!({ "protocolVersion": "2025-11-25" });
    let first = json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": asked });
    talk.say(&first.to_string()).await;
    let answer = read(&talk.hear().await.unwrap());
    assert_eq!(answer["result"]["protocolVersion"], "2025-06-18");
    talk.say(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .await;
    talk.say(&call("a", "lies über")).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], "a");
    let ran = talk.leave().await;
    assert_eq!((ran.code, ran.out.as_str()), (0, ""), "{ran:?}");

    let mut seen = server.seen();
    seen.sort_by_key(|request| request.body.len());
    let bearer = format!("Bearer {}", token());
    for request in &seen {
        assert_eq!(request.line, "POST /api/mcp");
        assert_eq!(request.header("authorization"), Some(bearer.as_str()));
        assert_eq!(
            request.header("accept"),
            Some("application/json, text/event-stream")
        );
        assert_eq!(request.headers.get_all("accept").iter().count(), 1);
        assert_eq!(request.header("content-type"), Some("application/json"));
    }
    let by = |method: &str| {
        let found = seen
            .iter()
            .find(|it| it.header("mcp-method") == Some(method));
        found.unwrap_or_else(|| panic!("no {method}"))
    };
    let version = "mcp-protocol-version";
    assert_eq!(by("initialize").header(version), None);
    assert_eq!(
        by("notifications/initialized").header(version),
        Some("2025-06-18")
    );
    assert_eq!(by("tools/call").header(version), Some("2025-06-18"));
    assert_eq!(
        by("tools/call").header("mcp-name"),
        Some("=?base64?bGllcyDDvGJlcg==?=")
    );
}

#[tokio::test]
async fn a_newer_client_says_the_version_each_time() {
    let server = Fake::start(|request, _| echo(request)).await;
    let mut talk = Home::with_token(&server).talk("mcp --tools all");
    let about = json!({ "io.modelcontextprotocol/protocolVersion": "2026-07-28" });
    let list =
        json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": about } });
    talk.say(&list.to_string()).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], 1);
    let seen = server.seen();
    assert_eq!(seen[0].line, "POST /api/mcp?tools=all");
    assert_eq!(seen[0].header("mcp-protocol-version"), Some("2026-07-28"));
    assert_eq!(seen[0].header("mcp-name"), None);
}

#[tokio::test]
async fn answers_come_when_they_are_ready() {
    let late = Arc::new(Notify::new());
    let gate = Arc::clone(&late);
    let server = Fake::start_slow(move |request, _| {
        let gate = Arc::clone(&gate);
        async move {
            if request.header("mcp-name") == Some("slow") {
                gate.notified().await;
            }
            echo(&request)
        }
    })
    .await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call(1, "slow")).await;
    for id in 2..20 {
        talk.say(&call(id, "quick")).await;
    }
    let mut quick = Vec::new();
    for _ in 2..20 {
        quick.push(read(&talk.hear().await.unwrap())["id"].as_u64().unwrap());
    }
    quick.sort_unstable();
    assert!(quick.iter().copied().eq(2..20), "{quick:?}");
    // Whoever closes its end still gets the answers that are on their way.
    let leaving = talk.leave();
    late.notify_one();
    let ran = leaving.await;
    assert_eq!((ran.code, read(&ran.out)["id"].as_u64()), (0, Some(1)));
}

/// Says when it is dropped.
struct Gone(Arc<Notify>);

impl Drop for Gone {
    fn drop(&mut self) {
        self.0.notify_one();
    }
}

#[tokio::test]
async fn a_cancelled_request_is_dropped_and_not_answered() {
    let (arrived, dropped) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
    let (here, gone) = (Arc::clone(&arrived), Arc::clone(&dropped));
    let server = Fake::start_slow(move |request, _| {
        let (here, gone) = (Arc::clone(&here), Arc::clone(&gone));
        async move {
            if request.header("mcp-name") == Some("slow") {
                let _gone = Gone(gone);
                here.notify_one();
                std::future::pending::<()>().await;
            }
            echo(&request)
        }
    })
    .await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call("x", "slow")).await;
    arrived.notified().await;
    let cancel =
        r#"{"jsonrpc":"2.0","method":"notifications/cancelled","params":{"requestId":"x"}}"#;
    talk.say(cancel).await;
    tokio::time::timeout(Duration::from_secs(5), dropped.notified())
        .await
        .unwrap();
    talk.say(&call("y", "quick")).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], "y");
    assert_eq!(talk.leave().await.out, "");
    assert_eq!(
        server.seen().len(),
        2,
        "the server learns of it by the connection"
    );
}

#[tokio::test]
async fn a_large_message_goes_through_in_both_directions() {
    let server = Fake::start(|request, _| echo(request)).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    let text = "ä\u{202e}\"".repeat(1024 * 1024 / 7 + 1);
    let large = json!({ "jsonrpc": "2.0", "id": 1, "method": "x", "params": { "text": text } });
    let large = large.to_string();
    assert!(large.len() > 1024 * 1024);
    // Both at once, because neither fits into a pipe.
    let answer = {
        let mut hear = Home::with_token(&server).talk("mcp");
        hear.say(&large).await;
        hear.hear().await.unwrap()
    };
    assert_eq!(read(&answer)["result"]["asked"]["text"], text.as_str());
    talk.say("").await;
    assert_eq!(talk.leave().await.out, "");
}

#[tokio::test]
async fn a_client_is_told_when_the_server_does_not_answer() {
    let gone = Fake::always(200, "{}").await.address;
    let home = Home::new()
        .set("ZTL_SERVER", &gone)
        .set("ZTL_TOKEN", &token());
    let mut talk = home.talk("mcp");
    talk.say(&call(7, "x")).await;
    let answer = read(&talk.hear().await.unwrap());
    assert_eq!(
        (answer["id"].as_u64(), answer["error"]["code"].as_i64()),
        (Some(7), Some(-32000))
    );
    let message = answer["error"]["message"].as_str().unwrap();
    assert!(
        message.contains(&format!("no answer from {gone}")),
        "{message}"
    );
    // It goes on: the server may come back.
    talk.say(&call(8, "x")).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], 8);
    assert_eq!(talk.leave().await.code, 0);
}

#[tokio::test]
async fn an_error_of_the_protocol_is_passed_on_and_any_other_is_explained() {
    let server = Fake::start(|request, _| match request.header("mcp-name") {
        Some("protocol") => json(
            400,
            r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32001,"message":"mismatch"}}"#,
        ),
        Some("refused") => error(401, "unauthenticated", "sign in first", None),
        Some("old") => error(404, "unknown_route", "no such route", None),
        _ => (StatusCode::BAD_GATEWAY, "<html>\nBad gateway").into_response(),
    })
    .await;
    let mut talk = Home::with_token(&server).talk("mcp");
    for (name, code, text) in [
        ("protocol", -32001, "mismatch"),
        ("refused", -32000, "unauthenticated: sign in first"),
        ("old", -32000, "does not offer MCP"),
        ("proxy", -32000, "502 Bad Gateway"),
    ] {
        talk.say(&call(1, name)).await;
        let answer = read(&talk.hear().await.unwrap());
        assert_eq!(
            (&answer["id"], &answer["error"]["code"]),
            (&json!(1), &json!(code)),
            "{name}"
        );
        let message = answer["error"]["message"].as_str().unwrap();
        assert!(message.contains(text), "{name}: {message}");
    }
    talk.say("nonsense").await;
    assert_eq!(read(&talk.hear().await.unwrap())["error"]["code"], -32700);
}

#[tokio::test]
async fn a_token_command_does_not_take_the_first_message() {
    let server = Fake::start(|request, _| echo(request)).await;
    let home = Home::with_profile(&server.address);
    let settings = std::fs::read_to_string(home.path("config/ztl/config.toml")).unwrap();
    let script = format!("cat >&2; echo {}", token());
    let settings = format!("{settings}token_command = [\"sh\", \"-c\", \"{script}\"]\n");
    home.write("config/ztl/config.toml", &settings);
    let mut talk = home.talk("mcp");
    talk.say(&call(1, "x")).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], 1);
    assert_eq!(talk.leave().await.err, "");
}

#[tokio::test]
async fn it_does_not_start_without_a_token() {
    let server = Fake::always(200, "{}").await;
    let home = Home::with_profile(&server.address);
    home.keep_session(&server.address);
    let ran = home.run("mcp").await;
    assert!(
        ran.failed(3).contains("sign in with `ztl login`"),
        "{ran:?}"
    );
}
