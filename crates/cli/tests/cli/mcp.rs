//! `ztl mcp`, with a client on one side and an endpoint on the other.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use zettel_test_support::until;

use axum::http::StatusCode;
use axum::response::{IntoResponse as _, Response};
use serde_json::{Value, json};
use tokio::sync::{Notify, Semaphore};

use crate::support::{FOR_LONG, Fake, Home, Seen, current_token, error, json, token};

/// Answers a request with what it asked for, and a notification with nothing.
fn echo(request: &Seen) -> Response {
    if request.line == "GET /api/token" {
        return json(
            200,
            &current_token("write", r#"{"kind":"workspace","mcp":"allowed"}"#),
        );
    }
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

/// What came from the client. The program itself asks once whose token it has.
fn posts(server: &Fake) -> Vec<Seen> {
    let mut seen = server.seen();
    seen.retain(|request| request.line != "GET /api/token");
    seen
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

    let mut seen = posts(&server);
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
    let seen = posts(&server);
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
        posts(&server).len(),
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
        _ => {
            let answer = (StatusCode::BAD_GATEWAY, FOR_LONG, "<html>\nBad gateway");
            answer.into_response()
        }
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
async fn an_answer_to_somebody_else_is_none() {
    let server = Fake::start(|request, _| {
        json(
            200,
            match request.header("mcp-name") {
                Some("null") => {
                    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"not read"}}"#
                }
                Some("without") => {
                    r#"{"jsonrpc":"2.0","error":{"code":-32600,"message":"not taken"}}"#
                }
                Some("other") => r#"{"jsonrpc":"2.0","id":99,"result":{}}"#,
                Some("text") => r#"{"jsonrpc":"2.0","id":"5","result":{}}"#,
                _ => r#"{"jsonrpc":"2.0","id":5}"#,
            },
        )
    })
    .await;
    let mut talk = Home::with_token(&server).talk("mcp");
    for (name, text) in [
        ("null", "the server answered: not read"),
        ("without", "the server answered: not taken"),
        ("other", "nothing about this request"),
        ("text", "nothing about this request"),
        ("empty", "nothing about this request"),
    ] {
        talk.say(&call(5, name)).await;
        let answer = read(&talk.hear().await.unwrap());
        assert_eq!(
            (&answer["id"], &answer["error"]["code"]),
            (&json!(5), &json!(-32000)),
            "{name}"
        );
        let message = answer["error"]["message"].as_str().unwrap();
        assert!(message.contains(text), "{name}: {message}");
    }
    assert_eq!(talk.leave().await.out, "");
}

/// An endpoint that answers `slow` calls only when it is told to.
async fn patient() -> (Fake, Arc<Semaphore>) {
    let gate = Arc::new(Semaphore::new(0));
    let held = Arc::clone(&gate);
    let server = Fake::start_slow(move |request, _| {
        let held = Arc::clone(&held);
        async move {
            if request
                .header("mcp-name")
                .is_some_and(|name| name.starts_with("slow"))
            {
                held.acquire().await.unwrap().forget();
            }
            echo(&request)
        }
    })
    .await;
    (server, gate)
}

#[tokio::test]
async fn only_so_many_requests_wait_at_once() {
    let (server, gate) = patient().await;
    let mut talk = Home::with_token(&server).talk("mcp");
    for id in 0..64 {
        talk.say(&call(id, "slow")).await;
    }
    talk.say(&call(64, "slow")).await;
    let refused = read(&talk.hear().await.unwrap());
    assert_eq!(refused["id"], 64);
    let message = refused["error"]["message"].as_str().unwrap();
    assert!(message.contains("too many requests"), "{message}");
    gate.add_permits(64);
    let mut answered = Vec::new();
    for _ in 0..64 {
        let answer = read(&talk.hear().await.unwrap());
        assert!(answer.get("result").is_some(), "{answer}");
        answered.push(answer["id"].as_u64().unwrap());
    }
    answered.sort_unstable();
    assert!(answered.into_iter().eq(0..64));
    // There is room again.
    talk.say(&call(65, "quick")).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], 65);
}

#[tokio::test]
async fn two_requests_with_one_id_get_the_answer_to_the_second() {
    let (server, gate) = patient().await;
    let mut talk = Home::with_token(&server).talk("mcp");
    for (count, name) in [(1, "slow 1"), (2, "slow 2")] {
        talk.say(&call(1, name)).await;
        // The server lets them go on in the order in which they came.
        until("the server has the request", async || {
            Ok(posts(&server).len() >= count)
        })
        .await
        .unwrap();
    }
    gate.add_permits(1);
    talk.say(&call(3, "quick")).await;
    assert_eq!(read(&talk.hear().await.unwrap())["id"], 3);
    gate.add_permits(1);
    let ran = talk.leave().await;
    assert_eq!(ran.out.lines().count(), 1, "{ran:?}");
    assert_eq!(read(&ran.out)["result"]["asked"]["name"], "slow 2");
}

#[tokio::test]
async fn a_refused_notification_is_noted_and_not_answered() {
    let server = Fake::start(|_, _| error(401, "unauthenticated", "sign in first", None)).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)
        .await;
    let ran = talk.leave().await;
    assert_eq!((ran.code, ran.out.as_str()), (0, ""));
    assert!(
        ran.err
            .contains("did not take a notification: unauthenticated: sign in first"),
        "{ran:?}"
    );
}

#[tokio::test]
async fn a_lost_call_may_have_been_done() {
    let server =
        Fake::start(|_, _| (StatusCode::GATEWAY_TIMEOUT, FOR_LONG, "").into_response()).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call(1, "create_page")).await;
    let answer = talk.hear().await.unwrap();
    assert!(answer.contains("It may have been done"), "{answer}");
    talk.say(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)
        .await;
    let answer = talk.hear().await.unwrap();
    assert!(!answer.contains("It may have been done"), "{answer}");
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
    talk.leave().await;
}

#[tokio::test]
async fn it_says_at_its_start_what_the_token_may_do() {
    const ALL: &str = r#"{"kind":"workspace","mcp":"allowed"}"#;
    const SPACE: &str = r#"{"kind":"space","space_id":"0192f3a4-5b6c-7d8e-9f00-112233445566"}"#;
    for (scope, reach, may) in [
        // A server that comes after this one says no more than the kind.
        ("read", r#"{"kind":"workspace"}"#, "read"),
        ("write", ALL, "read and write"),
        ("full", ALL, "read, write, share and delete for good"),
        (
            "admin",
            ALL,
            "read, write, share, delete for good and manage the workspace",
        ),
        ("read", SPACE, "read"),
        ("write", SPACE, "read and write"),
    ] {
        let server = Fake::start(move |request, _| match request.line.as_str() {
            "GET /api/token" => json(200, &current_token(scope, reach)),
            _ => echo(request),
        })
        .await;
        let mut talk = Home::with_token(&server).talk("mcp");
        until("it has asked about the token", async || {
            Ok(!server.seen().is_empty())
        })
        .await
        .unwrap();
        // It has the answer when that of a later request is there, or soon after, and says so beside its answers.
        talk.say(&call(1, "x")).await;
        talk.hear().await.unwrap();
        talk.hear_beside().await.unwrap();
        let ran = talk.leave().await;
        assert_eq!(ran.out, "");
        let want = format!(
            "ztl: the token Backup of Ana, now member, workspace family, scope {scope}. It may at \
             most {may}, where its owner may do that. Where: "
        );
        assert!(ran.err.starts_with(&want), "{ran:?}");
    }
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

#[tokio::test]
async fn each_call_of_a_tool_has_a_key_of_its_own() {
    let server = Fake::start(|request, _| echo(request)).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    for id in [1, 2] {
        talk.say(&call(id, "create_page")).await;
        talk.hear().await.unwrap();
    }
    talk.say(r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#)
        .await;
    talk.hear().await.unwrap();
    let seen = posts(&server);
    let keys: Vec<_> = seen.iter().map(|it| it.header("change-key")).collect();
    let [Some(first), Some(second), None] = keys.as_slice() else {
        panic!("{keys:?}");
    };
    assert_ne!(first, second);
}

/// The server is away for a moment, and lets the second one in.
#[tokio::test]
async fn a_message_that_the_server_could_not_take_is_sent_again() {
    let server = Fake::start(|request, _| match request.header("mcp-name") {
        Some("told") => {
            let content = json!({ "code": "unavailable" });
            let result = json!({ "isError": true, "structuredContent": content });
            let answer = json!({ "jsonrpc": "2.0", "id": 1, "result": result });
            json(200, &answer.to_string())
        }
        _ => echo(request),
    })
    .await;
    // What a tool says about its own trouble is its answer. The server has tried again by then.
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call(1, "told")).await;
    let told = read(&talk.hear().await.unwrap());
    assert_eq!(told["result"]["structuredContent"]["code"], "unavailable");
    assert_eq!(posts(&server).len(), 1);

    let refused = Arc::new(AtomicBool::new(false));
    let server = Fake::start(move |request, _| {
        let is_call = request.header("mcp-name").is_some();
        if is_call && !refused.swap(true, Ordering::SeqCst) {
            return error(503, "unavailable", "the database does not answer", None);
        }
        echo(request)
    })
    .await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call(1, "create_page")).await;
    let answer = read(&talk.hear().await.unwrap());
    assert_eq!(answer["result"]["asked"]["name"], "create_page");
    let seen = posts(&server);
    let keys: Vec<_> = seen.iter().map(|it| it.header("change-key")).collect();
    let [Some(first), Some(again)] = keys.as_slice() else {
        panic!("{keys:?}");
    };
    assert_eq!(first, again, "one call has one key");
}

/// A server that has the first call and hangs up, and answers the second one like this.
async fn hangs_up_first(second: impl Fn() -> Response + Clone + Send + Sync + 'static) -> Fake {
    let is_gone = Arc::new(AtomicBool::new(false));
    Fake::start(move |request, _| {
        if request.header("mcp-name").is_none() {
            return echo(request);
        }
        // What serves this connection ends with it, and nothing of an answer arrives.
        assert!(is_gone.swap(true, Ordering::SeqCst), "it hangs up");
        second()
    })
    .await
}

fn failure(code: &str) -> Response {
    let made = json!({ "kind": "page", "page_id": "7" });
    let content = json!({ "code": code, "message": "no", "field": null, "made": made });
    let result = json!({ "isError": true, "structuredContent": content });
    json(
        200,
        &json!({ "jsonrpc": "2.0", "id": 1, "result": result }).to_string(),
    )
}

/// The model knows nothing of the first one. If it heard of a failure it would call again, with another key.
#[tokio::test]
async fn an_answer_to_the_second_try_is_one_to_both() {
    let server = hangs_up_first(|| failure("already_done")).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call(1, "create_page")).await;
    let result = read(&talk.hear().await.unwrap())["result"].take();
    assert_eq!(result["isError"], false);
    let made = json!({ "kind": "page", "page_id": "7" });
    let done = json!({ "done": true, "made": made });
    assert_eq!(result["structuredContent"], done);
    assert_eq!(posts(&server).len(), 2);

    let server = hangs_up_first(|| failure("unavailable")).await;
    let mut talk = Home::with_token(&server).talk("mcp");
    talk.say(&call(1, "create_page")).await;
    let result = read(&talk.hear().await.unwrap())["result"].take();
    assert_eq!(result["isError"], true);
    let said = result["structuredContent"]["message"].as_str().unwrap();
    assert!(said.contains("It may have been done"), "{said}");

    // The endpoint refuses without a look at what was done.
    for (status, code) in [
        (401, "unauthenticated"),
        (403, "forbidden"),
        (400, "bad_request"),
        (404, "unknown_route"),
    ] {
        let server = hangs_up_first(move || error(status, code, "no", None)).await;
        let mut talk = Home::with_token(&server).talk("mcp");
        talk.say(&call(1, "create_page")).await;
        let answer = read(&talk.hear().await.unwrap());
        let said = answer["error"]["message"].as_str().unwrap();
        assert!(said.contains("It may have been done"), "{code}: {said}");
    }
}
