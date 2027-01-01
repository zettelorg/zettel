//! What it says, in both protocols.

use std::convert::Infallible;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use futures_util::{StreamExt as _, stream};
use serde_json::{Value, json};

use crate::reads::next_step;
use crate::vectors::{self, Meaning};
use crate::{FORGETFUL, KEY, MODEL, Misbehaviour, Step, WITHOUT_TOOLS};

/// What it says when nothing else is asked for.
const READY: &str = "ready";
/// The tool of a check.
const LOOK_UP: &str = "look_up";
/// About so many characters of a text come at once.
const PIECE: usize = 12;

#[derive(Clone, Copy)]
enum Speaks {
    Claude,
    Compatible,
}

#[derive(Clone, Copy)]
pub(crate) struct Asked<'a> {
    pub(crate) route: &'a str,
    pub(crate) headers: &'a HeaderMap,
    pub(crate) body: &'a Value,
}

pub(crate) async fn answer(
    Asked {
        route,
        headers,
        body,
    }: Asked<'_>,
    needs_key: bool,
    how: Option<Misbehaviour>,
    meaning: &Meaning,
    step: impl FnOnce() -> Option<Step>,
) -> Response {
    let sent = headers.get(header::AUTHORIZATION);
    let sent = sent.and_then(|it| it.to_str().ok()).unwrap_or_default();
    let sent = sent.trim_start_matches("Bearer ");
    if let Some(how) = &how
        && let Some(refusal) = refused(how, sent).await
    {
        return refusal;
    }
    if needs_key && sent != KEY {
        return refusal(StatusCode::UNAUTHORIZED, "there is no such key");
    }
    if let Some(words) = how.as_ref().and_then(|how| cannot(how, body)) {
        return refusal(StatusCode::BAD_REQUEST, &words);
    }
    let speaks = match route {
        "GET /v1/models" => return models(headers),
        "POST /v1/embeddings" => return vectors::answer(body, meaning, how.as_ref()).await,
        "POST /v1/messages" => Speaks::Claude,
        "POST /v1/chat/completions" => Speaks::Compatible,
        _ => return refusal(StatusCode::NOT_FOUND, "there is nothing here"),
    };
    let model = body["model"].as_str().unwrap_or_default();
    if ![MODEL, WITHOUT_TOOLS, FORGETFUL].contains(&model) {
        return refusal(StatusCode::NOT_FOUND, "there is no such model");
    }
    if body["tools"].is_array() && model == WITHOUT_TOOLS {
        return refusal(StatusCode::BAD_REQUEST, "this model does not support tools");
    }
    if !body["tools"].is_array() && !body["tool_choice"].is_null() {
        return refusal(
            StatusCode::BAD_REQUEST,
            "`tool_choice` is only for a request with tools",
        );
    }
    let step = match step() {
        Some(step) => step,
        None if offers(body, LOOK_UP) => Step::Call {
            name: LOOK_UP.to_owned(),
            input: json!({ "word": "boiler" }),
        },
        None if body["tools"].is_array() => next_step(body),
        None => Step::Say(reply(model, &body["messages"][0]["content"].to_string())),
    };
    streamed(speaks, &step, how)
}

/// What it says about a request that asks for more than it can or knows.
fn cannot(how: &Misbehaviour, body: &Value) -> Option<String> {
    if *how == Misbehaviour::OnlyMaxTokens {
        let newer = ["stream_options", "max_completion_tokens"];
        let newer = newer.into_iter().find(|name| !body[*name].is_null())?;
        return Some(format!("Unsupported parameter: {newer}"));
    }
    let Misbehaviour::AtMost(most) = how else {
        return None;
    };
    let asked = [&body["max_tokens"], &body["max_completion_tokens"]];
    let asked = asked.into_iter().find_map(Value::as_u64)?;
    (asked > u64::from(*most)).then(|| {
        format!(
            "max_tokens is too large: {asked}. This model supports at most {most} completion tokens"
        )
    })
}

/// The answer of a provider that does not come as far as a model.
async fn refused(how: &Misbehaviour, sent: &str) -> Option<Response> {
    match how {
        Misbehaviour::Hang => std::future::pending().await,
        Misbehaviour::Refuse(status) => {
            let status = StatusCode::from_u16(*status).unwrap_or(StatusCode::IM_A_TEAPOT);
            let refusal = refusal(status, &format!("not with the key {sent}"));
            let busy = status == StatusCode::TOO_MANY_REQUESTS;
            Some(if busy {
                ([(header::RETRY_AFTER, "7")], refusal).into_response()
            } else {
                refusal
            })
        }
        Misbehaviour::Redirect(to) => {
            let to = [(header::LOCATION, to.clone())];
            Some((StatusCode::TEMPORARY_REDIRECT, to).into_response())
        }
        Misbehaviour::Nonsense
        | Misbehaviour::BreakOff
        | Misbehaviour::Endless
        | Misbehaviour::LongLine
        | Misbehaviour::FailInside
        | Misbehaviour::Pause
        | Misbehaviour::OnlyMaxTokens
        | Misbehaviour::AtMost(_) => None,
    }
}

pub(crate) fn refusal(status: StatusCode, message: &str) -> Response {
    let error = json!({ "type": "invalid_request_error", "message": message });
    (status, Json(json!({ "type": "error", "error": error }))).into_response()
}

/// Whoever says which version of the Messages API they speak wants its list.
fn models(headers: &HeaderMap) -> Response {
    let names = [MODEL, WITHOUT_TOOLS, FORGETFUL];
    let data = if headers.contains_key("anthropic-version") {
        let model = |name| {
            json!({
                "type": "model", "id": name, "display_name": name,
                "created_at": "2026-12-01T00:00:00Z", "max_input_tokens": 1_000_000,
                "max_tokens": 128_000, "capabilities": null, "deprecated_at": null,
                "retires_at": null, "line": null, "allowed_fallback_models": null,
            })
        };
        names.map(model).to_vec()
    } else {
        names
            .map(|name| json!({ "id": name, "object": "model" }))
            .to_vec()
    };
    let list = json!({ "data": data, "has_more": false, "first_id": null, "last_id": null });
    Json(list).into_response()
}

/// The password, if it is asked for one and has not forgotten it.
fn reply(model: &str, question: &str) -> String {
    let password = question.split_once("The password is ");
    let password = password.and_then(|(_, rest)| rest.split('.').next());
    match password {
        Some(password) if model != FORGETFUL => password.to_owned(),
        Some(_) => "There is no password in what you sent.".to_owned(),
        None => READY.to_owned(),
    }
}

/// Whether the request has a tool of this name, in either protocol.
fn offers(body: &Value, name: &str) -> bool {
    let mut tools = body["tools"].as_array().into_iter().flatten();
    tools.any(|tool| tool["name"] == name || tool["function"]["name"] == name)
}

fn streamed(speaks: Speaks, step: &Step, how: Option<Misbehaviour>) -> Response {
    let whole = match speaks {
        Speaks::Claude => claude(step),
        Speaks::Compatible => compatible(step),
    };
    let first = whole.first().cloned().unwrap_or_default();
    let body = match how {
        Some(Misbehaviour::Nonsense) => {
            Body::from("event: message_start\ndata: {\"choices\": <html>\n\n")
        }
        Some(Misbehaviour::BreakOff) => {
            // What came before is sent once the next piece is not there at once.
            let breaks = stream::once(async {
                tokio::task::yield_now().await;
                Err(std::io::Error::other("it breaks off here"))
            });
            let begun = stream::iter([Ok(Bytes::from(first))]);
            Body::from_stream(begun.chain(breaks))
        }
        // It begins to answer, and stays quiet then.
        Some(Misbehaviour::Pause) => {
            let half = whole.len() / 2;
            let begun: Vec<_> = whole.into_iter().take(half).collect();
            let begun = stream::iter([Ok::<_, Infallible>(Bytes::from(begun.concat()))]);
            Body::from_stream(begun.chain(stream::pending()))
        }
        Some(Misbehaviour::Endless) => endless(first.clone(), first),
        Some(Misbehaviour::LongLine) => endless("data: ".to_owned(), "x".repeat(64 << 10)),
        Some(Misbehaviour::FailInside) => {
            let error = json!({ "type": "overloaded_error", "message": "too many ask" });
            let error = json!({ "type": "error", "error": error });
            Body::from(format!("{first}event: error\ndata: {error}\n\n"))
        }
        _ => Body::from(whole.concat()),
    };
    ([(header::CONTENT_TYPE, "text/event-stream")], body).into_response()
}

pub(crate) fn endless(first: String, more: String) -> Body {
    let pieces = stream::unfold(Some(first), move |next| {
        let more = more.clone();
        async move {
            // Whoever does not read any more has to be noticed.
            tokio::task::yield_now().await;
            Some((Ok::<_, Infallible>(Bytes::from(next?)), Some(more)))
        }
    });
    Body::from_stream(pieces)
}

/// `text` in pieces, as a model writes it.
fn pieces(text: &str) -> Vec<String> {
    let characters: Vec<char> = text.chars().collect();
    let pieces = characters.chunks(PIECE);
    pieces.map(|piece| piece.iter().collect()).collect()
}

fn compatible(step: &Step) -> Vec<String> {
    let event = |delta: Value, finish: Value| {
        let choice = json!({ "index": 0, "delta": delta, "finish_reason": finish });
        format!("data: {}\n\n", json!({ "choices": [choice] }))
    };
    let (deltas, finish) = match step {
        Step::Call { name, input } => {
            let function = json!({ "name": name, "arguments": input.to_string() });
            let call =
                json!({ "index": 0, "id": "call_1", "type": "function", "function": function });
            (vec![json!({ "tool_calls": [call] })], "tool_calls")
        }
        Step::Say(text) => (said(text), "stop"),
        Step::CutOff(text) => (said(text), "length"),
        Step::Decline => (Vec::new(), "content_filter"),
    };
    let mut events = vec![event(
        json!({ "role": "assistant", "content": "" }),
        Value::Null,
    )];
    events.extend(deltas.into_iter().map(|delta| event(delta, Value::Null)));
    events.push(event(json!({}), finish.into()));
    let usage = json!({ "prompt_tokens": 9, "completion_tokens": 4 });
    events.push(format!(
        "data: {}\n\n",
        json!({ "choices": [], "usage": usage })
    ));
    events.push("data: [DONE]\n\n".to_owned());
    events
}

fn said(text: &str) -> Vec<Value> {
    let pieces = pieces(text).into_iter();
    pieces.map(|piece| json!({ "content": piece })).collect()
}

fn claude(step: &Step) -> Vec<String> {
    let event = |event: Value| {
        let name = event["type"].as_str().unwrap_or_default();
        format!("event: {name}\ndata: {event}\n\n")
    };
    let usage = json!({ "input_tokens": 9, "output_tokens": 1 });
    let message = json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": MODEL, "content": [],
        "stop_reason": null, "stop_sequence": null, "usage": usage,
    });
    let text = json!({ "type": "text", "text": "" });
    let written = |text: &str| {
        let pieces = pieces(text).into_iter();
        let deltas = pieces.map(|piece| json!({ "type": "text_delta", "text": piece }));
        deltas.collect::<Vec<_>>()
    };
    let (block, deltas, stop) = match step {
        Step::Call { name, input } => {
            let block = json!({ "type": "tool_use", "id": "toolu_1", "name": name, "input": {} });
            let part = input.to_string();
            let delta = json!({ "type": "input_json_delta", "partial_json": part });
            (block, vec![delta], "tool_use")
        }
        Step::Say(said) => (text, written(said), "end_turn"),
        Step::CutOff(said) => (text, written(said), "max_tokens"),
        Step::Decline => (text, Vec::new(), "refusal"),
    };
    let deltas = deltas
        .into_iter()
        .map(|delta| json!({ "type": "content_block_delta", "index": 0, "delta": delta }));
    let ended = json!({ "stop_reason": stop, "stop_sequence": null });
    let begins = [
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
    ];
    let ends = [
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": ended, "usage": { "output_tokens": 4 } }),
        json!({ "type": "message_stop" }),
    ];
    let all = begins.into_iter().chain(deltas).chain(ends);
    all.map(event).collect()
}
