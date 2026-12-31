use serde_json::{Value, json};

use super::*;

fn read(body: Value) -> Result<HelpAsked, WrongField> {
    serde_json::from_value::<NewTextHelp>(body)
        .unwrap()
        .try_into()
}

#[test]
fn a_task_has_what_belongs_to_it_and_nothing_else() {
    let line = json!([{ "id": "a", "indent": 0, "content": { "type": "paragraph", "text": [] } }]);
    for (body, field) in [
        (json!({ "task": "improve" }), "blocks"),
        (json!({ "task": "improve", "blocks": [] }), "blocks"),
        (json!({ "task": "translate", "blocks": line }), "language"),
        (
            json!({ "task": "improve", "blocks": line, "language": "French" }),
            "language",
        ),
        (json!({ "task": "own", "blocks": line }), "instruction"),
        (
            json!({ "task": "shorten", "blocks": line, "instruction": "Rhyme" }),
            "instruction",
        ),
        (json!({ "task": "continue", "blocks": line }), "blocks"),
        (
            json!({ "task": "summarise", "blocks": line, "before": line }),
            "before",
        ),
    ] {
        assert_eq!(read(body.clone()).unwrap_err().field, field, "{body}");
    }
    let french = read(json!({ "task": "translate", "blocks": line, "language": " French " }));
    let language = "French".to_owned().try_into().unwrap();
    assert!(
        matches!(french, Ok(HelpAsked::Change { how: TextChange::Translate(it), .. }) if it == language)
    );
    let new = read(json!({ "task": "own", "instruction": "A poem", "before": line }));
    assert!(matches!(new, Ok(HelpAsked::Write { wish: Some(_), .. })));
    let on = read(json!({ "task": "continue" }));
    assert!(matches!(on, Ok(HelpAsked::Write { wish: None, .. })));
}

#[test]
fn nothing_of_a_text_is_shown_by_debug() {
    let line = json!([{ "id": null, "indent": 0, "content": { "type": "paragraph", "text": [
        { "type": "text", "text": "a secret", "marks": [] },
    ] } }]);
    let body = json!({ "task": "own", "blocks": line, "instruction": "keep the secret" });
    let new: NewTextHelp = serde_json::from_value(body).unwrap();
    let shown = format!("{new:?} {:?}", HelpAsked::try_from(new.clone()));
    assert!(!shown.contains("secret"), "{shown}");
}
