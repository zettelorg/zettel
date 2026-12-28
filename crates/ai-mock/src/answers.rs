//! What it says, in both protocols.

use std::convert::Infallible;

use axum::Json;
use axum::body::{Body, Bytes};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use futures_util::stream;
use serde_json::{Value, json};

use crate::{FORGETFUL, KEY, MODEL, Misbehaviour, WITHOUT_TOOLS};

/// What it says when nothing else is asked for.
const READY: &str = "ready";

#[derive(Clone, Copy)]
enum Speaks {
    Claude,
    Compatible,
}

pub(crate) async fn answer(
    route: &str,
    headers: &HeaderMap,
    body: &Value,
    needs_key: bool,
    how: Option<Misbehaviour>,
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
    if how == Some(Misbehaviour::OnlyMaxTokens) && !body["max_completion_tokens"].is_null() {
        let message = "Unsupported parameter: max_completion_tokens";
        return refusal(StatusCode::BAD_REQUEST, message);
    }
    let speaks = match route {
        "GET /v1/models" => return models(headers),
        "POST /v1/messages" => Speaks::Claude,
        "POST /v1/chat/completions" => Speaks::Compatible,
        _ => return refusal(StatusCode::NOT_FOUND, "there is nothing here"),
    };
    let model = body["model"].as_str().unwrap_or_default();
    if ![MODEL, WITHOUT_TOOLS, FORGETFUL].contains(&model) {
        return refusal(StatusCode::NOT_FOUND, "there is no such model");
    }
    let has_tool = body["tools"].is_array();
    if has_tool && model == WITHOUT_TOOLS {
        return refusal(StatusCode::BAD_REQUEST, "this model does not support tools");
    }
    let said = reply(model, &body["messages"][0]["content"].to_string());
    streamed(speaks, has_tool, &said, how)
}

/// The answer of a provider that does not come as far as a model.
async fn refused(how: &Misbehaviour, sent: &str) -> Option<Response> {
    match how {
        Misbehaviour::Hang => std::future::pending().await,
        Misbehaviour::Refuse(status) => {
            let status = StatusCode::from_u16(*status).unwrap_or(StatusCode::IM_A_TEAPOT);
            Some(refusal(status, &format!("not with the key {sent}")))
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
        | Misbehaviour::OnlyMaxTokens => None,
    }
}

fn refusal(status: StatusCode, message: &str) -> Response {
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

fn streamed(speaks: Speaks, has_tool: bool, said: &str, how: Option<Misbehaviour>) -> Response {
    let whole = match speaks {
        Speaks::Claude => claude(has_tool, said),
        Speaks::Compatible => compatible(has_tool, said),
    };
    let first = whole.first().cloned().unwrap_or_default();
    let body = match how {
        Some(Misbehaviour::Nonsense) => {
            Body::from("event: message_start\ndata: {\"choices\": <html>\n\n")
        }
        Some(Misbehaviour::BreakOff) => {
            let broken = std::io::Error::other("it breaks off here");
            let pieces = [Ok(Bytes::from(first)), Err(broken)];
            Body::from_stream(stream::iter(pieces))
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

fn endless(first: String, more: String) -> Body {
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

fn compatible(has_tool: bool, said: &str) -> Vec<String> {
    let event = |delta: Value, finish: Value| {
        let choice = json!({ "index": 0, "delta": delta, "finish_reason": finish });
        format!("data: {}\n\n", json!({ "choices": [choice] }))
    };
    let (delta, finish) = if has_tool {
        let function = json!({ "name": "look_up", "arguments": "{\"word\":\"boiler\"}" });
        let call = json!({ "index": 0, "id": "call_1", "type": "function", "function": function });
        (json!({ "tool_calls": [call] }), "tool_calls")
    } else {
        (json!({ "content": said }), "stop")
    };
    vec![
        event(json!({ "role": "assistant", "content": "" }), Value::Null),
        event(delta, Value::Null),
        event(json!({}), finish.into()),
        "data: [DONE]\n\n".to_owned(),
    ]
}

fn claude(has_tool: bool, said: &str) -> Vec<String> {
    let event = |event: Value| {
        let name = event["type"].as_str().unwrap_or_default();
        format!("event: {name}\ndata: {event}\n\n")
    };
    let usage = json!({ "input_tokens": 9, "output_tokens": 1 });
    let message = json!({
        "id": "msg_1", "type": "message", "role": "assistant", "model": MODEL, "content": [],
        "stop_reason": null, "stop_sequence": null, "usage": usage,
    });
    let (block, delta, stop) = if has_tool {
        let block = json!({ "type": "tool_use", "id": "toolu_1", "name": "look_up", "input": {} });
        let part = "{\"word\":\"boiler\"}";
        let delta = json!({ "type": "input_json_delta", "partial_json": part });
        (block, delta, "tool_use")
    } else {
        let block = json!({ "type": "text", "text": "" });
        (
            block,
            json!({ "type": "text_delta", "text": said }),
            "end_turn",
        )
    };
    let ended = json!({ "stop_reason": stop, "stop_sequence": null });
    [
        json!({ "type": "message_start", "message": message }),
        json!({ "type": "content_block_start", "index": 0, "content_block": block }),
        json!({ "type": "content_block_delta", "index": 0, "delta": delta }),
        json!({ "type": "content_block_stop", "index": 0 }),
        json!({ "type": "message_delta", "delta": ended, "usage": { "output_tokens": 4 } }),
        json!({ "type": "message_stop" }),
    ]
    .map(event)
    .to_vec()
}
