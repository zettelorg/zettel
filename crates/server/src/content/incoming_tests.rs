use anyhow::Result;
use axum::body::to_bytes;
use axum::extract::State;
use axum::routing::put;
use axum::{Extension, Router};
use tower::ServiceExt as _;
use zettel_api::{WriteBody, WriteMarkdown};

use super::*;
use crate::content::refused::TOO_MUCH_TO_READ;
use crate::content::testing::Stage;

/// `one` as often as it fits in so many bytes.
fn filled(one: &str, bytes: usize) -> String {
    vec![one; bytes / (one.len() + 1)].join(",")
}

fn paragraph(text: &str) -> String {
    format!(
        r#"{{"mode":"append","blocks":[{{"indent":0,"content":{{"type":"paragraph","text":[{text}]}}}}]}}"#
    )
}

fn blocks(blocks: &str) -> String {
    format!(r#"{{"mode":"replace","expected":null,"blocks":[{blocks}]}}"#)
}

fn table(rows: &str) -> String {
    blocks(&format!(
        r#"{{"indent":0,"content":{{"type":"table","rows":[{rows}]}}}}"#
    ))
}

/// The most that reading it takes at one moment, beside the bytes.
fn peak<T: DeserializeOwned>(json: &str) -> usize {
    let taken = allocation_counter::measure(|| drop(parse::<T>(json.as_bytes())));
    usize::try_from(taken.bytes_max).unwrap()
}

/// Requests of about so many bytes with many values in few of them.
fn hostile_blocks(size: usize) -> Vec<(&'static str, String)> {
    let mark = r#"{"type":"bold"}"#;
    let marked = |marks: String| format!(r#"{{"type":"text","text":"a","marks":[{marks}]}}"#);
    let some = marked(filled(mark, 3_000));
    let cell = r#"{"kind":"data","columns":1,"rows":1,"text":[]}"#;
    let sentence = "some words ".repeat(8);
    let sentence = format!(
        r#"{{"indent":0,"content":{{"type":"paragraph","text":[{{"type":"text","text":"{sentence}","marks":[]}}]}}}}"#
    );
    let long = "a".repeat(size);
    let long = format!(r#"{{"type":"text","text":"{long}","marks":[]}}"#);
    let breaks = filled(r#"{"type":"line_break"}"#, size);
    let empty = filled(r#"{"type":"text","text":"","marks":[]}"#, size);
    let dividers = filled(r#"{"indent":0,"content":{"type":"divider"}}"#, size);
    let cells = format!(r#"{{"cells":[{}]}}"#, filled(cell, size));
    vec![
        ("line breaks", paragraph(&breaks)),
        (
            "one letter with all marks",
            paragraph(&marked(filled(mark, size))),
        ),
        ("letters with many marks", paragraph(&filled(&some, size))),
        ("empty texts", paragraph(&empty)),
        ("dividers", blocks(&dividers)),
        ("cells", table(&cells)),
        ("rows", table(&filled(r#"{"cells":[]}"#, size))),
        ("sentences", blocks(&filled(&sentence, size))),
        ("numbers for blocks", blocks(&filled("1", size))),
        ("lists for blocks", blocks(&filled("[]", size))),
        ("nothing that is known", blocks(&filled("{}", size))),
        ("one long text", paragraph(&long)),
    ]
}

fn hostile_markdown(size: usize) -> Vec<(&'static str, String)> {
    let lines = "a\\n".repeat(size / 3);
    let pieces = filled(r#"{"old":"a","new":"b"}"#, size);
    let version = "0".repeat(64);
    vec![
        (
            "Markdown",
            format!(r#"{{"mode":"append","markdown":"{lines}"}}"#),
        ),
        (
            "pieces",
            format!(r#"{{"mode":"exchange","expected":"{version}","pieces":[{pieces}]}}"#),
        ),
    ]
}

fn expect_enough<T: DeserializeOwned>(all: Vec<(&'static str, String)>) {
    for (what, json) in all {
        let (taken, said) = (
            peak::<T>(&json) + json.len(),
            weigh_request(json.as_bytes()),
        );
        println!("{what}: {} KiB of {}", taken >> 10, said >> 10);
        assert!(taken <= said, "{what}: {taken} of {said}");
    }
}

/// Whoever claims memory before anything is read has to know what that takes at most. A list has twice the room that
/// it needs when it has just grown, so this looks at several sizes.
#[test]
fn reading_a_text_takes_no_more_than_was_claimed_for_it() {
    for size in [600 << 10, 800 << 10, 1_100 << 10] {
        expect_enough::<WriteBody>(hostile_blocks(size));
        expect_enough::<WriteMarkdown>(hostile_markdown(size));
    }
}

/// None of these is what the route takes, so 400 is the answer to one that was read.
#[tokio::test]
async fn a_text_for_which_there_is_no_memory_is_not_read() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, scope) = (&stage.state, &stage.scope);
    let lists = |bytes| Bytes::from(format!("[{}]", filled("[]", bytes)));
    let told = read::<WriteBody>(state, scope, lists(100 << 10)).await;
    assert!(matches!(told, Err(AppError::BadRequest { .. })), "{told:?}");
    // It would never fit, whoever else is here.
    let told = read::<WriteBody>(state, scope, lists(7 << 20)).await;
    let refusal = told.unwrap_err().to_string();
    assert_eq!(refusal, AppError::from(TOO_MUCH_TO_READ).to_string());
    // Others have all there is, for longer than somebody waits.
    let all = state.collab().room_for_content().unwrap().all;
    let others = claim(state, (scope.workspace_id(), UserId::generate()), all).await?;
    tokio::time::pause();
    let told = read::<WriteBody>(state, scope, lists(100 << 10)).await;
    assert!(matches!(told, Err(AppError::PageBusy)), "{told:?}");
    tokio::time::resume();
    drop(others);
    stage.close().await
}

/// What of a request with a name is left for the handler.
async fn look(
    State(state): State<AppState>,
    Extension(caller): Extension<Principal>,
    request: Request,
) -> Result<String, AppError> {
    let (mut parts, body) = request.into_parts();
    let mut named = 0;
    let add = |piece: &[u8]| named += piece.len();
    name_text(&state, &caller, (&mut parts, body), add).await?;
    let is_kept = parts.extensions.get::<Incoming>().is_some();
    let went_by = parts.extensions.get::<WentBy>().is_some();
    Ok(format!("kept {is_kept}, went by {went_by}, named {named}"))
}

#[tokio::test]
async fn only_what_a_writer_sends_is_kept_for_the_handler() -> Result<()> {
    let stage = Stage::new().await?;
    let app = Router::new().route("/{workspace_id}/{page_id}", put(look));
    let app = app
        .layer(Extension(stage.caller.clone()))
        .with_state(stage.state.clone());
    let nowhere = PageId(uuid::Uuid::now_v7());
    for (page, expected) in [
        (stage.pages.child, "kept true, went by false, named 5"),
        (nowhere, "kept false, went by true, named 5"),
        (stage.pages.trashed, "kept false, went by true, named 5"),
    ] {
        let address = format!("/{}/{}", stage.scope.workspace_id().0, page.0);
        let request = Request::put(address).body(Body::from("bytes"))?;
        let response = app.clone().oneshot(request).await?;
        let told = to_bytes(response.into_body(), 100).await?;
        assert_eq!(std::str::from_utf8(&told)?, expected);
    }
    drop(app);
    stage.close().await
}
