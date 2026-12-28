use serde_json::{Value, json};

use crate::testing::{ROUTE, complaints, good, only, reference, with};
use crate::{Answer, Exposure, Reason};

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
