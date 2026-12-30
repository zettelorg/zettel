use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::time::Duration;

use axum::Extension;
use axum::body::{Body, to_bytes};
use axum::http::{HeaderMap, Request, StatusCode};
use axum::routing::get;
use serde_json::{Value, json};
use tokio::sync::Semaphore;
use tower::ServiceExt as _;
use zettel_api::TokenScope;

use super::*;
use crate::Shown;
use crate::testing::{caller, catalog_of_the_api};

/// How a client speaks: since 2026-07-28 every request stands for itself, and before that it began with
/// `initialize`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Era {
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

pub(super) fn request(era: Era, method: &str, mut params: Value) -> Request<Body> {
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

pub(super) fn endpoint(api: Router, caller: Caller) -> Router {
    let service = service(
        api,
        &catalog_of_the_api(),
        "1.2.3",
        CancellationToken::new(),
    )
    .unwrap();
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
        assert_eq!(tools.len(), 9, "{era:?}");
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

/// A client may compare two answers, or keep them, and a model reads them as they are. So every byte is what it
/// would be if `rmcp` had written the answer itself, with the fields of every object by their names.
#[tokio::test]
async fn an_answer_is_written_as_it_always_was() {
    let list =
        r#"[{"icon":"‹U+E0041›","id":1,"name":"a \"b\" \\ ä","tags":[{"a":{},"b":null},[]]}]"#;
    let app = endpoint(
        api(|| async {
            json!([{ "name": "a \"b\" \\ ä", "id": 1, "tags": [{ "b": null, "a": {} }, []], "icon": "\u{e0041}" }])
        }),
        caller(TokenScope::Read),
    );
    let sorted = format!(r#"{{"items":{list}}}"#);
    let refusal = r#"{"code":"bad_request","field":"x","message":"`x` is not known here"}"#;
    for (arguments, answer, is_error) in [
        (json!({}), sorted.as_str(), false),
        (json!({ "x": 1 }), refusal, true),
    ] {
        for era in ERAS {
            let call = json!({ "name": "list_groups", "arguments": arguments });
            let response = app.clone().oneshot(request(era, "tools/call", call));
            let (parts, body) = response.await.unwrap().into_parts();
            let body = to_bytes(body, usize::MAX).await.unwrap();
            let begins = match era {
                Era::New => r#""resultType":"complete","#,
                Era::Old(_) => "",
            };
            let text = Value::from(answer);
            let expected = format!(
                r#"{{"jsonrpc":"2.0","id":7,"result":{{{begins}"content":[{{"type":"text","text":{text}}}],"structuredContent":{answer},"isError":{is_error}}}}}"#
            );
            assert_eq!(std::str::from_utf8(&body).unwrap(), expected, "{era:?}");
            let length = parts.headers["content-length"].to_str().unwrap();
            assert_eq!(length.parse(), Ok(expected.len()));
        }
    }
}

/// `rmcp` writes what a client sends as the name of its request into the answer.
#[tokio::test]
async fn nothing_that_a_client_sends_is_taken_for_the_place_of_the_answer() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    let mark = "01a2b3be-781e-76d5-bc9a-45261f736352";
    let id = format!("{{\"{mark}\":true}}");
    let body = json!({ "jsonrpc": "2.0", "id": id, "method": "tools/call",
                       "params": { "name": "list_groups", "arguments": {} } });
    let mut request = call(Era::Old("2025-11-25"), "list_groups");
    *request.body_mut() = body.to_string().into();
    let (status, _, body) = send(&app, request).await;
    assert_eq!((status.as_u16(), &body["id"]), (200, &json!(id)));
    let items = &body["result"]["structuredContent"]["items"];
    assert_eq!(items.as_array().map(Vec::len), Some(1));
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

/// A client that shows a picture beside the name of a server gets Zettel's icon, whichever way it asks.
#[tokio::test]
async fn it_brings_its_icon() {
    let app = endpoint(plain(), caller(TokenScope::Read));
    let about = result(&app, request(Era::New, "server/discover", json!({}))).await;
    let hello = json!({ "protocolVersion": "2025-11-25", "capabilities": {},
                        "clientInfo": { "name": "old", "version": "1" } });
    let old = result(&app, request(Era::Old("2025-11-25"), "initialize", hello)).await;
    for server in [
        &about["_meta"]["io.modelcontextprotocol/serverInfo"],
        &old["serverInfo"],
    ] {
        assert_eq!(server["title"], "Zettel");
        let icons = server["icons"].as_array().unwrap();
        assert_eq!(icons.len(), 1, "{server}");
        assert_eq!(icons[0]["mimeType"], "image/png");
        assert_eq!(icons[0]["sizes"], json!(["64x64"]));
        let picture = icons[0]["src"].as_str().unwrap();
        let picture = picture.strip_prefix("data:image/png;base64,").unwrap();
        let png = base64::Engine::decode(&base64::engine::general_purpose::STANDARD, picture);
        assert_eq!(png.unwrap(), include_bytes!("icon-64x64.png"));
    }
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
        for name in ["create_token", "download_file", "nothing"] {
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

/// The route would allow it as long as nobody else can read the page then.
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
    let service = service(
        plain(),
        &catalog_of_the_api(),
        "1",
        CancellationToken::new(),
    )
    .unwrap();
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

/// Says that a call is over, whether it has answered or was dropped.
struct Over(Arc<Semaphore>);

impl Drop for Over {
    fn drop(&mut self) {
        self.0.add_permits(1);
    }
}

/// `rmcp` runs a call in a task of its own, which goes on for nobody.
#[tokio::test]
async fn a_client_that_leaves_stops_its_call() {
    for era in ERAS {
        let wrote = Arc::new(AtomicU32::new(0));
        // A call says that it began, waits at the door, writes, and says that it is over.
        let [began, door, over] = [0; 3].map(|permits| Arc::new(Semaphore::new(permits)));
        let slow = {
            let (wrote, began) = (wrote.clone(), began.clone());
            let (door, over) = (door.clone(), over.clone());
            move || {
                let (wrote, began) = (wrote.clone(), began.clone());
                let (door, over) = (door.clone(), over.clone());
                async move {
                    began.add_permits(1);
                    let _over = Over(over);
                    door.acquire().await.unwrap().forget();
                    wrote.fetch_add(1, SeqCst);
                    json!([])
                }
            }
        };
        let app = endpoint(api(slow), caller(TokenScope::Read));
        let patience = Duration::from_secs(30);
        let leaves = async {
            let mut asking = Box::pin(app.clone().oneshot(call(era, "list_groups")));
            tokio::select! {
                answer = &mut asking => panic!("it did not wait: {:?}", answer.map(|answer| answer.status())),
                began = began.acquire() => began.unwrap().forget(),
            }
        };
        tokio::time::timeout(patience, leaves).await.unwrap();
        // Nobody waits for the answer now, so the call ends where it is.
        let ended = tokio::time::timeout(patience, over.acquire()).await;
        ended
            .unwrap_or_else(|_| panic!("{era:?}: it went on"))
            .unwrap()
            .forget();
        assert_eq!(wrote.load(SeqCst), 0, "{era:?}: it went on");
        // Whoever stays gets the answer.
        door.add_permits(1);
        assert_eq!(
            result(&app, call(era, "list_groups")).await["isError"],
            false
        );
        assert_eq!(wrote.load(SeqCst), 1);
    }
}

#[tokio::test]
async fn a_panic_is_answered() {
    for era in ERAS {
        let app = endpoint(api(|| async { panic!("a bug") }), caller(TokenScope::Read));
        let answer = tokio::time::timeout(Duration::from_secs(5), async {
            result(&app, call(era, "list_groups")).await
        });
        let answer = answer.await.unwrap();
        assert_eq!(answer["structuredContent"]["code"], "internal");
    }
}

/// The server has `Options` from the address.
#[tokio::test]
async fn the_long_list_is_there_for_whoever_asks() {
    let service = service(
        plain(),
        &catalog_of_the_api(),
        "1",
        CancellationToken::new(),
    )
    .unwrap();
    let app = Router::new()
        .route("/api/mcp", service)
        .layer(Extension(Options { tools: Shown::All }))
        .layer(Extension(caller(TokenScope::Read)));
    let list = result(&app, request(Era::New, "tools/list", json!({}))).await;
    let tools = list["tools"].as_array().unwrap();
    assert!(tools.iter().any(|tool| tool["name"] == "list_members"));
    assert!(!tools.iter().any(|tool| tool["name"] == "run_tool"));
}
