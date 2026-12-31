use std::convert::Infallible;

use anyhow::Result;
use axum::body::to_bytes;
use axum::extract::State;
use axum::http::Method;
use axum::routing::put;
use axum::{Extension, Router};
use futures_util::{Stream, stream};
use tokio::time::Instant;
use tower::ServiceExt as _;
use zettel_api::{ApiErrorCode, WriteBody, WriteMarkdown};
use zettel_db::Db;
use zettel_test_support::{passes, unreachable_pool};

use super::*;
use crate::content::refused::TOO_MUCH_TO_READ;
use crate::content::testing::Stage;
use crate::{ApiError, Config};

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

/// What the document says of a text that is put in one of these forms.
fn documented(form: &str) -> Documented {
    let route = format!("/api/workspaces/{{workspace_id}}/pages/{{page_id}}/{form}");
    Documented::at(&Method::PUT, &route).unwrap()
}

/// The most that reading it takes at one moment, beside the bytes: to look at its names, and then to make the text of it.
fn peak<T: DeserializeOwned>(form: Documented, json: &str) -> usize {
    let taken = allocation_counter::measure(|| drop(form.read::<T>(json.as_bytes())));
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

fn expect_enough<T: DeserializeOwned>(form: &str, all: Vec<(&'static str, String)>) {
    let form = documented(form);
    // The document is read once, by whoever comes first. A list is no object, whatever that may leave out.
    assert!(form.read::<T>(b"[]").is_err());
    for (what, json) in all {
        let (taken, said) = (
            peak::<T>(form, &json) + json.len(),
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
        expect_enough::<WriteBody>("body", hostile_blocks(size));
        expect_enough::<WriteMarkdown>("markdown", hostile_markdown(size));
    }
}

/// None of these is what the route takes, so 400 is the answer to one that was read.
#[tokio::test]
async fn a_text_for_which_there_is_no_memory_is_not_read() -> Result<()> {
    let stage = Stage::new().await?;
    let (state, scope) = (&stage.state, &stage.scope);
    let body = documented("body");
    let lists = |bytes| Bytes::from(format!("[{}]", filled("[]", bytes)));
    let told = read::<WriteBody>(state, scope, lists(100 << 10), body).await;
    assert!(matches!(told, Err(AppError::BadRequest { .. })), "{told:?}");
    // It would never fit, whoever else is here.
    let told = read::<WriteBody>(state, scope, lists(7 << 20), body).await;
    let refusal = told.unwrap_err().to_string();
    assert_eq!(refusal, AppError::from(TOO_MUCH_TO_READ).to_string());
    // Others have all there is, for longer than somebody waits.
    let all = state.collab().room_for_content().unwrap().all;
    let others = claim(state, (scope.workspace_id(), UserId::generate()), all).await?;
    tokio::time::pause();
    let told = read::<WriteBody>(state, scope, lists(100 << 10), body).await;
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

/// Nothing that these need is in a database.
fn without_a_database() -> AppState {
    AppState::new(
        Db::from_pool(unreachable_pool().unwrap()),
        Config::for_tests(),
    )
}

/// A part of `size` bytes every second, `parts` of them.
fn paced(size: usize, parts: usize) -> impl Stream<Item = Result<Bytes, Infallible>> {
    stream::iter(0..parts).then(move |_| async move {
        passes(Duration::from_secs(1)).await;
        Ok(Bytes::from(vec![b'x'; size]))
    })
}

/// Somebody sends a text that is said to have so many bytes. How many came in, or what they are told, and after how
/// many seconds.
async fn sent(
    state: &AppState,
    says: usize,
    body: impl Stream<Item = Result<Bytes, Infallible>> + Send + 'static,
) -> (Result<usize, (ApiErrorCode, String)>, u64) {
    let headers = HeaderMap::from_iter([(header::CONTENT_LENGTH, says.into())]);
    let body = Body::from_stream(body);
    let began = Instant::now();
    let received = receive(state, UserId::generate(), &headers, body).await;
    let told = received
        .map(|incoming| incoming.bytes.len())
        .map_err(|error| {
            let message = error.to_string();
            (ApiError::from(error).code(), message)
        });
    (told, began.elapsed().as_secs())
}

const MIB: usize = 1 << 20;

#[tokio::test(start_paused = true)]
async fn a_large_text_on_a_slow_line_comes_in() {
    let state = without_a_database();
    // 256 kbit/s, and what that leaves for one of two who send at once.
    for speed in [32_000, 17_000] {
        let parts = 3 * MIB / speed;
        let (told, seconds) = sent(&state, parts * speed, paced(speed, parts)).await;
        assert_eq!(told, Ok(parts * speed));
        assert_eq!(seconds, parts as u64);
    }
}

/// There are places for eight. Whoever stops, or sends a byte now and then, keeps nobody from one for long.
#[tokio::test(start_paused = true)]
async fn whoever_sends_a_large_text_too_slowly_loses_the_place() {
    let state = without_a_database();
    let most = stream::iter([Ok(Bytes::from(vec![b'x'; 7_900_000]))]);
    let stops = || most.clone().chain(stream::pending());
    let trickles = || most.clone().chain(paced(1000, 10_000));
    let (stopped, trickled) = tokio::join!(
        futures_util::future::join_all((0..4).map(|_| sent(&state, 8_000_000, stops()))),
        futures_util::future::join_all((0..4).map(|_| sent(&state, 8_000_000, trickles()))),
    );
    for (told, seconds) in stopped.into_iter().chain(trickled) {
        let (code, message) = told.unwrap_err();
        // No refusal: nobody has looked whether the same request came before.
        assert_eq!(code, ApiErrorCode::Unavailable);
        assert!(message.contains("changed nothing"), "{message}");
        assert!((5..=10).contains(&seconds), "{seconds}");
    }

    // All places are taken by such senders, and somebody else comes.
    let taken = async {
        let all = (0..8).map(|_| sent(&state, 8_000_000, stops()));
        futures_util::future::join_all(all).await
    };
    let honest = async {
        passes(Duration::from_millis(10)).await;
        sent(
            &state,
            2 * MIB,
            stream::iter([Ok(vec![b'x'; 2 * MIB].into())]),
        )
        .await
    };
    let (_, (told, _)) = tokio::join!(taken, honest);
    assert_eq!(told, Ok(2 * MIB));
}

/// These hold no place, and have the time that every request has.
#[tokio::test(start_paused = true)]
async fn a_short_text_may_take_its_time() {
    let state = without_a_database();
    let (told, seconds) = sent(&state, 20, paced(1, 20)).await;
    assert_eq!((told, seconds), (Ok(20), 20));
}

/// Whoever does not say how much comes has to wait like for a large one, and keeps nobody else once it is a short one.
#[tokio::test(start_paused = true)]
async fn only_a_large_text_keeps_the_turn_of_its_account() {
    let (state, account) = (without_a_database(), UserId::generate());
    let nothing_said = HeaderMap::new();
    let send = |size| {
        let bytes = Ok::<_, Infallible>(Bytes::from(vec![b'x'; size]));
        let body = Body::from_stream(stream::iter([bytes]));
        receive(&state, account, &nothing_said, body)
    };
    let short = send(5).await.unwrap();
    assert!(short.turn.is_none(), "{short:?}");
    let large = send(2 * MIB).await.unwrap();
    assert!(large.turn.is_some());
    let refused = send(5).await;
    assert!(matches!(refused, Err(AppError::PageBusy)), "{refused:?}");
    // One that is here as a whole says so by itself, as that of a tool.
    let whole = receive(&state, account, &nothing_said, Body::from("short")).await;
    assert_eq!(whole.unwrap().bytes, "short");
    drop(large);
    assert_eq!(send(5).await.unwrap().bytes.len(), 5);
}

#[tokio::test(start_paused = true)]
async fn no_text_is_larger_than_it_may_be_whatever_it_says() {
    let state = without_a_database();
    let endless = stream::repeat_with(|| Ok(Bytes::from(vec![b'x'; 1 << 16])));
    for says in [100, 2 * MIB] {
        let (told, _) = sent(&state, says, endless.clone()).await;
        assert_eq!(told.unwrap_err().0, ApiErrorCode::PayloadTooLarge, "{says}");
    }
}
