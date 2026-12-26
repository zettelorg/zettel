use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;

use axum::Extension;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::get;
use serde_json::json;
use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use tower::ServiceExt as _;
use zettel_api::TokenScope;

use super::*;
use crate::testing::{caller, catalog_of_the_api};
use crate::{Place, Places, Shown};

/// How a client speaks: since 2026-07-28 every request stands for itself, and before that it began with
/// `initialize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Era {
    New,
    Old(&'static str),
}

const NEW: &str = "2026-07-28";
const ERAS: [Era; 4] = [
    Era::New,
    Era::Old("2025-11-25"),
    Era::Old("2025-06-18"),
    Era::Old("2025-03-26"),
];

fn request(era: Era, method: &str, mut params: Value) -> Request<Body> {
    let mut request = Request::post("/api/mcp")
        .header("host", "notes.example.org")
        .header("content-type", "application/json")
        .header("accept", "application/json, text/event-stream");
    match era {
        Era::New => {
            request = request
                .header("mcp-protocol-version", NEW)
                .header("mcp-method", method);
            if let Some(name) = params["name"].as_str() {
                request = request.header("mcp-name", name);
            }
            params["_meta"] = json!({
                "io.modelcontextprotocol/protocolVersion": NEW,
                "io.modelcontextprotocol/clientInfo": { "name": "test", "version": "1" },
                "io.modelcontextprotocol/clientCapabilities": {},
            });
        }
        Era::Old(version) => {
            if method != "initialize" {
                request = request.header("mcp-protocol-version", version);
            }
        }
    }
    let body = json!({ "jsonrpc": "2.0", "id": 7, "method": method, "params": params });
    request.body(body.to_string().into()).unwrap()
}

fn call(era: Era, tool: &str) -> Request<Body> {
    request(era, "tools/call", json!({ "name": tool, "arguments": {} }))
}

fn endpoint(api: Router, caller: Caller) -> Router {
    let service = service(api, &catalog_of_the_api(), "1.2.3").unwrap();
    Router::new()
        .route("/api/mcp", service)
        .layer(Extension(Options::default()))
        .layer(Extension(caller))
}

async fn send(app: &Router, request: Request<Body>) -> (StatusCode, HeaderMap, Value) {
    let answer = app.clone().oneshot(request).await.unwrap();
    let (parts, body) = answer.into_parts();
    let body = to_bytes(body, usize::MAX).await.unwrap();
    let body = serde_json::from_slice(&body)
        .unwrap_or_else(|_| String::from_utf8_lossy(&body).into_owned().into());
    (parts.status, parts.headers, body)
}

/// The result of a request that succeeds.
async fn result(app: &Router, request: Request<Body>) -> Value {
    let (status, headers, mut body) = send(app, request).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(headers["content-type"], "application/json");
    assert_eq!(body["id"], 7);
    assert!(!headers.contains_key("mcp-session-id"));
    body["result"].take()
}

const GROUPS: &str = "/api/workspaces/{workspace_id}/groups";

/// An API with one route behind `list_groups`.
fn api<F: Future<Output = Value> + Send + 'static>(
    answer: impl Fn() -> F + Clone + Send + Sync + 'static,
) -> Router {
    Router::new().route(
        GROUPS,
        get(move || async move { axum::Json(answer().await) }),
    )
}

fn plain() -> Router {
    api(|| async { json!([{ "name": "Parents\u{e0041}" }]) })
}

#[tokio::test]
async fn both_eras_get_the_same_tools_and_answers() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    for era in ERAS {
        let list = result(&app, request(era, "tools/list", json!({}))).await;
        let tools = list["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 8, "{era:?}");
        assert!(tools.iter().any(|tool| tool["name"] == "find_tools"));
        // The fields that only the new version has.
        let is_new = era == Era::New;
        assert_eq!(
            list["ttlMs"],
            if is_new { json!(300_000) } else { json!(null) }
        );
        assert_eq!(
            list["cacheScope"],
            if is_new {
                json!("private")
            } else {
                json!(null)
            }
        );

        let answer = result(&app, call(era, "list_groups")).await;
        assert_eq!(answer["isError"], false);
        let expected = json!({ "items": [{ "name": "Parents‹U+E0041›" }] });
        assert_eq!(answer["structuredContent"], expected, "{era:?}");
        assert_eq!(answer["content"][0]["type"], "text");
        let text = answer["content"][0]["text"].as_str().unwrap();
        assert_eq!(serde_json::from_str::<Value>(text).unwrap(), expected);
    }
}

#[tokio::test]
async fn it_says_what_it_is_and_what_the_token_may() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    let about = result(&app, request(Era::New, "server/discover", json!({}))).await;
    let versions: Vec<_> = VERSIONS.iter().map(ProtocolVersion::as_str).collect();
    assert_eq!(about["supportedVersions"], json!(versions));
    assert_eq!(about["capabilities"], json!({ "tools": {} }));
    assert_eq!(about["cacheScope"], "private");
    let server = &about["_meta"]["io.modelcontextprotocol/serverInfo"];
    assert_eq!(
        (&server["name"], &server["version"]),
        (&json!("zettel"), &json!("1.2.3"))
    );
    assert!(
        about["instructions"]
            .as_str()
            .unwrap()
            .contains("change nothing")
    );

    for (asked, answered) in [
        ("2025-11-25", "2025-11-25"),
        ("2025-06-18", "2025-06-18"),
        ("2025-03-26", "2025-03-26"),
        ("2024-11-05", "2025-11-25"),
    ] {
        let hello = json!({ "protocolVersion": asked, "capabilities": {},
                            "clientInfo": { "name": "old", "version": "1" } });
        let about = result(&app, request(Era::Old(asked), "initialize", hello)).await;
        assert_eq!(about["protocolVersion"], answered);
        assert_eq!(about["serverInfo"]["name"], "zettel");
        assert!(
            about["instructions"]
                .as_str()
                .unwrap()
                .contains("change nothing")
        );
    }
    let ready = json!({ "jsonrpc": "2.0", "method": "notifications/initialized" });
    let mut request = request(Era::Old("2025-11-25"), "x", json!({}));
    *request.body_mut() = ready.to_string().into();
    assert_eq!(send(&app, request).await.0, 202);
}

/// What is wrong with a call is for the model to read, and what is no call at all is not.
#[tokio::test]
async fn a_refusal_is_an_answer_and_an_unknown_tool_is_an_error() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    for era in ERAS {
        let wrong = json!({ "name": "list_groups", "arguments": { "workspace_id": "x" } });
        let answer = result(&app, request(era, "tools/call", wrong)).await;
        assert_eq!(answer["isError"], true);
        assert_eq!(answer["structuredContent"]["code"], "bad_request");
        assert_eq!(answer["structuredContent"]["field"], "workspace_id");
        for name in ["create_token", "upload_file", "nothing"] {
            let (status, _, body) = send(&app, call(era, name)).await;
            assert_eq!(
                (status.as_u16(), &body["error"]["code"]),
                (200, &json!(-32602)),
                "{name}"
            );
        }
    }
    for method in [
        "resources/list",
        "prompts/list",
        "logging/setLevel",
        "subscriptions/listen",
    ] {
        let params = json!({ "level": "info", "notifications": {} });
        let (status, _, body) = send(&app, request(Era::New, method, params)).await;
        assert_eq!(
            (status.as_u16(), &body["error"]["code"]),
            (404, &json!(-32601)),
            "{method}"
        );
    }
}

/// A name that comes back in a refusal can carry a message like any other text.
#[tokio::test]
async fn a_refusal_shows_what_is_hidden_as_well() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    let run = json!({ "name": "run_tool", "arguments": { "name": "x\u{e0041}", "arguments": {} } });
    let answer = result(&app, request(Era::New, "tools/call", run)).await;
    let message = answer["structuredContent"]["message"].as_str().unwrap();
    assert!(message.contains("`x‹U+E0041›`"), "{message}");
}

/// The route would allow it as long as nobody else can read the page then, and a person would have approved
/// something else.
#[tokio::test]
async fn consent_takes_a_token_that_may_share() {
    let app = endpoint(plain(), caller(TokenScope::Write));
    let answer = result(&app, call(Era::New, "move_page_changing_access")).await;
    assert_eq!(answer["structuredContent"]["code"], "not_with_this_token");
}

#[tokio::test]
async fn only_post_is_answered_and_nothing_without_a_caller() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    for method in ["GET", "DELETE", "PUT"] {
        let request = Request::builder().method(method).uri("/api/mcp");
        let (status, headers, _) = send(&app, request.body(Body::empty()).unwrap()).await;
        assert_eq!(
            (status.as_u16(), &headers["allow"]),
            (405, &"POST".parse().unwrap())
        );
    }
    let service = service(plain(), &catalog_of_the_api(), "1").unwrap();
    let open = Router::new().route("/api/mcp", service);
    for request in [
        call(Era::New, "list_groups"),
        request(Era::New, "tools/list", json!({})),
        request(Era::New, "server/discover", json!({})),
    ] {
        let (_, _, body) = send(&open, request).await;
        assert_eq!(body["error"]["code"], -32603, "{body}");
    }
}

#[tokio::test]
async fn a_request_that_is_too_large_is_refused() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    for (size, expected) in [(BODY_LIMIT / 2, 200), (3 * BODY_LIMIT, 413)] {
        for era in ERAS {
            let long = json!({ "name": "find_tools", "arguments": { "query": "x".repeat(size) } });
            let (status, _, _) = send(&app, request(era, "tools/call", long)).await;
            assert_eq!(status, expected);
        }
    }
}

/// Eight for a token, as the server has it.
#[derive(Debug)]
struct Eight(Arc<Semaphore>);

impl Places for Eight {
    fn take(&self) -> Option<Place> {
        let permit: Option<OwnedSemaphorePermit> = self.0.clone().try_acquire_owned().ok();
        permit.map(|permit| Box::new(permit) as Place)
    }
}

fn with_places() -> (Caller, Arc<Semaphore>) {
    let places = Arc::new(Semaphore::new(8));
    let caller = Caller {
        places: Arc::new(Eight(places.clone())),
        ..caller(TokenScope::Read)
    };
    (caller, places)
}

/// Waits until `is_so`, or fails.
async fn eventually(is_so: impl Fn() -> bool) {
    for _ in 0..500 {
        if is_so() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(2)).await;
    }
    panic!("it never happened");
}

/// `rmcp` runs a call in a task of its own, which goes on for nobody.
#[tokio::test]
async fn a_client_that_leaves_stops_its_call() {
    for era in ERAS {
        let (began, wrote) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
        let (caller, places) = with_places();
        let slow = {
            let (began, wrote) = (began.clone(), wrote.clone());
            move || {
                let (began, wrote) = (began.clone(), wrote.clone());
                async move {
                    began.fetch_add(1, SeqCst);
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    wrote.fetch_add(1, SeqCst);
                    json!([])
                }
            }
        };
        let app = endpoint(api(slow), caller);
        let left = tokio::time::timeout(
            Duration::from_millis(50),
            app.clone().oneshot(call(era, "list_groups")),
        );
        assert!(left.await.is_err(), "it did not wait");
        assert_eq!(began.load(SeqCst), 1);
        eventually(|| places.available_permits() == 8).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(wrote.load(SeqCst), 0, "{era:?}: it went on");
        // Whoever stays gets the answer.
        assert_eq!(
            result(&app, call(era, "list_groups")).await["isError"],
            false
        );
        assert_eq!(wrote.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn a_panic_is_answered_and_gives_its_place_back() {
    for era in ERAS {
        let (caller, places) = with_places();
        let app = endpoint(api(|| async { panic!("a bug") }), caller);
        let answer = tokio::time::timeout(Duration::from_secs(5), async {
            result(&app, call(era, "list_groups")).await
        });
        let answer = answer.await.unwrap();
        assert_eq!(answer["structuredContent"]["code"], "internal");
        assert_eq!(places.available_permits(), 8);
    }
}

#[tokio::test]
async fn the_ninth_call_at_the_same_time_is_refused() {
    let (caller, places) = with_places();
    let gate = Arc::new(Semaphore::new(0));
    let wait = gate.clone();
    let app = endpoint(
        api(move || {
            let gate = wait.clone();
            async move {
                gate.acquire().await.unwrap().forget();
                json!([])
            }
        }),
        caller,
    );
    let mut running = tokio::task::JoinSet::new();
    for _ in 0..8 {
        let app = app.clone();
        running.spawn(async move { result(&app, call(Era::New, "list_groups")).await });
    }
    eventually(|| places.available_permits() == 0).await;
    let ninth = result(&app, call(Era::New, "list_groups")).await;
    let refusal = &ninth["structuredContent"];
    assert_eq!(
        (&ninth["isError"], &refusal["code"]),
        (&json!(true), &json!("rate_limited"))
    );
    assert_eq!(refusal["retry_after"], 1);
    // What is no call takes no place.
    result(&app, request(Era::New, "tools/list", json!({}))).await;
    gate.add_permits(8);
    while let Some(answer) = running.join_next().await {
        assert_eq!(answer.unwrap()["isError"], false);
    }
    assert_eq!(places.available_permits(), 8);
}

/// The server has `Options` from the address.
#[tokio::test]
async fn the_long_list_is_there_for_whoever_asks() {
    let service = service(plain(), &catalog_of_the_api(), "1").unwrap();
    let app = Router::new()
        .route("/api/mcp", service)
        .layer(Extension(Options { tools: Shown::All }))
        .layer(Extension(caller(TokenScope::Read)));
    let list = result(&app, request(Era::New, "tools/list", json!({}))).await;
    let tools = list["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "list_members"));
    assert!(!tools.iter().any(|tool| tool["name"] == "run_tool"));
}
