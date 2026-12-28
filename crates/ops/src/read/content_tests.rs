use serde_json::{Value, json};

use crate::testing::{ROUTE, complaints, content, good, only, reference, with};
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
    let archive = whole(Media::Zip);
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

/// A client that asks for a range of a file gets a 206 instead of the 200.
#[test]
fn bytes_can_be_had_in_ranges() {
    let bytes = json!({ "description": "", "content": { "application/octet-stream": {} } });
    let page = json!({ "description": "", "content": content(&reference("Page")) });
    let both = json!({ "200": bytes, "206": bytes, "304": { "description": "" } });
    let found = only(ROUTE, with(good(), &json!({ "responses": both })));
    let extent = Extent::WholeOrRange;
    let in_parts = Bytes {
        extent,
        ..whole(Media::File)
    };
    assert_eq!(found.answer, Answer::Bytes(in_parts));
    assert_eq!(found.tool, Exposure::Off(Reason::Bytes));

    for responses in [
        json!({ "206": bytes }),
        json!({ "200": page, "206": bytes }),
        json!({ "200": page, "206": page }),
        json!({ "200": bytes, "206": page }),
        json!({ "200": bytes, "206": { "description": "" } }),
        json!({ "204": { "description": "" }, "206": bytes }),
        json!({ "200": bytes, "206": { "description": "", "content": {
            "application/octet-stream": {}, "multipart/byteranges": {},
        } } }),
    ] {
        let found = complaints(&json!({ "responses": responses }), &json!({}));
        let [message] = found.as_slice() else {
            panic!("{responses}: {found:?}");
        };
        assert!(message.contains("a 206 is a range of bytes"), "{message}");
    }
    let three = json!({ "200": bytes, "201": bytes, "206": bytes });
    let found = complaints(&json!({ "responses": three }), &json!({}));
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].contains("both 200 and 201"), "{found:?}");
}

fn whole(media: Media) -> Bytes {
    let extent = Extent::Whole;
    Bytes { media, extent }
}
