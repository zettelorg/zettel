//! What an answer takes on its way through this crate, in bytes that are allocated. The answer of the route is
//! there before, and is not counted.

use axum::Router;
use axum::body::Bytes;
use axum::http::header;
use axum::routing::get;
use futures_util::StreamExt as _;
use serde_json::{Value, json};
use tokio::runtime::Builder;
use tower::ServiceExt as _;
use zettel_api::TokenScope;

use super::tests::{Era, endpoint, request};
use crate::testing::caller;

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// `one` as often as it fits.
fn filled(one: &str, bytes: usize) -> String {
    vec![one; bytes / (one.len() + 1)].join(",")
}

/// Calls a tool whose route answers this. What that takes at most at one moment, while the client gets piece after
/// piece, and how many bytes it gets.
fn taken(tool: &str, arguments: &Value, route: &str, answer: String) -> (usize, usize) {
    let answer = Bytes::from(answer);
    let json = [(header::CONTENT_TYPE, "application/json")];
    let route = format!("/api/workspaces/{{workspace_id}}/{route}");
    let api = Router::new().route(&route, get(move || async move { (json, answer) }));
    let app = endpoint(api, caller(TokenScope::Read));
    let call = |tool: &str, arguments: &Value| {
        let call = json!({ "name": tool, "arguments": arguments });
        app.clone().oneshot(request(Era::New, "tools/call", call))
    };
    let runtime = Builder::new_current_thread().enable_all().build().unwrap();
    // What is made once for all calls is there from then on.
    let first = call("find_tools", &json!({ "query": "x" }));
    runtime.block_on(first).unwrap();
    let mut sent = 0;
    let taken = allocation_counter::measure(|| {
        runtime.block_on(async {
            let answer = call(tool, arguments).await.unwrap();
            assert_eq!(answer.status(), 200);
            let mut pieces = answer.into_body().into_data_stream();
            while let Some(piece) = pieces.next().await {
                sent += piece.unwrap().len();
            }
        });
    });
    (usize::try_from(taken.bytes_max).unwrap(), sent)
}

/// Many ask for a long page at the same moment, and some of them take their time to read it. The bytes that the
/// route has made are there once for each of them, and this adds nothing that grows with the page.
#[test]
fn a_long_page_is_there_only_once() {
    let id = json!({ "page_id": "00000000-0000-7000-8000-000000000001" });
    let block = r#"{"indent":0,"content":{"type":"paragraph","text":[{"type":"text","text":"a \"word\"","marks":[]}]}}"#;
    let blocks = |bytes| format!(r#"{{"version":"1","blocks":[{}]}}"#, filled(block, bytes));
    let markdown = |bytes| {
        let markdown = "some words here\n\n".repeat(bytes / 17);
        json!({ "version": "1", "markdown": markdown }).to_string()
    };
    for size in [2 * MIB, 8 * MIB] {
        for (tool, route, answer) in [
            ("get_page_blocks", "pages/{page_id}/body", blocks(size)),
            (
                "get_page_recovery",
                "pages/{page_id}/recovery",
                blocks(size),
            ),
            ("read_page", "pages/{page_id}/markdown", markdown(size)),
        ] {
            let (taken, sent) = taken(tool, &id, route, answer);
            println!("{tool}: {} KiB for {} KiB", taken / KIB, size / KIB);
            assert!(sent > 2 * size, "{tool}: {sent}");
            assert!(taken < 400 * KIB, "{tool}: {} KiB", taken / KIB);
        }
    }
}

/// Of a list it takes a note where each item is, and sends the first part only.
#[test]
fn a_long_list_is_not_there_again_either() {
    let item = r#"{"id":"00000000-0000-7000-8000-000000000001","name":"Parents","members":[]}"#;
    let list = format!(r#"{{"items":[{}],"next":null}}"#, filled(item, 4 * MIB));
    let (taken, sent) = taken("list_groups", &json!({}), "groups", list);
    println!("{} KiB, sent {} KiB", taken / KIB, sent / KIB);
    assert!(sent < 200 * KIB, "{sent}");
    assert!(taken < 3 * MIB, "{} KiB", taken / KIB);
}
