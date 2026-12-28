use serde_json::{Value, json};

use crate::testing::{ROUTE, complaints, good, only, reference, with};
use crate::{Answer, Bytes, Exposure, Extent, Media, Reason};

/// Every event is of one type, and the document says of which.
#[test]
fn an_answer_can_be_a_stream_of_events() {
    let stream = |content: Value| json!({ "text/event-stream": content });
    let responses =
        |content: Value| json!({ "200": { "description": "", "content": stream(content) } });
    let events = json!({ "itemSchema": reference("Page") });
    let found = only(
        ROUTE,
        with(good(), &json!({ "responses": responses(events.clone()) })),
    );
    assert!(matches!(&found.answer, Answer::Events(event) if event.name() == "Page"));
    assert_eq!(found.tool, Exposure::Off(Reason::Events));

    let list = json!({ "type": "array", "items": reference("Page") });
    for (content, problem) in [
        (json!({}), "says with `item_schema`"),
        (
            json!({ "schema": reference("Page") }),
            "says with `item_schema`",
        ),
        (
            json!({ "schema": reference("Page"), "itemSchema": reference("Page") }),
            "says with `item_schema`",
        ),
        (json!({ "itemSchema": list }), "says with `item_schema`"),
        (
            json!({ "itemSchema": { "type": "string" } }),
            "has no name of its own",
        ),
    ] {
        let found = complaints(
            &json!({ "responses": responses(content.clone()) }),
            &json!({}),
        );
        assert_eq!(found.len(), 1, "{content}: {found:?}");
        assert!(found[0].contains(problem), "{content}: {found:?}");
    }
    // Nobody sends one.
    let body = json!({ "content": stream(events), "required": true });
    let found = complaints(&json!({ "requestBody": body }), &json!({}));
    assert!(found[0].contains("the body: needs one"), "{found:?}");
}

/// An archive is made while it is sent. The document says what it is, there is no part of it to ask for, and
/// nobody sends one that way: bytes that are sent are `application/octet-stream`, which is what the limits of an
/// upload go by.
#[test]
fn an_answer_of_bytes_may_be_an_archive() {
    let zip = json!({ "description": "", "content": { "application/zip": {} } });
    let found = only(ROUTE, with(good(), &json!({ "responses": { "200": zip } })));
    let (media, extent) = (Media::Zip, Extent::Whole);
    let archive = Bytes { media, extent };
    assert_eq!(found.answer, Answer::Bytes(archive));
    assert_eq!(found.tool, Exposure::Off(Reason::Bytes));

    let file = json!({ "description": "", "content": { "application/octet-stream": {} } });
    for responses in [
        json!({ "200": zip, "206": zip }),
        json!({ "200": zip, "206": file }),
        json!({ "200": file, "206": zip }),
    ] {
        let found = complaints(&json!({ "responses": responses }), &json!({}));
        assert_eq!(found.len(), 1, "{responses}: {found:?}");
        assert!(found[0].contains("a 206 is a range of bytes"), "{found:?}");
    }
    for kind in [
        "application/x-tar",
        "application/zip; charset=utf-8",
        "Application/Zip",
    ] {
        let other = json!({ "200": { "description": "", "content": { kind: {} } } });
        let found = complaints(&json!({ "responses": other }), &json!({}));
        assert_eq!(found.len(), 1, "{kind}: {found:?}");
        assert!(
            found[0].contains("or, for an answer, an application/zip"),
            "{found:?}"
        );
    }
    let sent = json!({ "content": { "application/zip": {} }, "required": true });
    let found = complaints(&json!({ "requestBody": sent }), &json!({}));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(
        found[0].contains("the body: needs one application/json"),
        "{found:?}"
    );
}
