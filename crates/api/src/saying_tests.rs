use serde_json::{Value, json};

use super::*;

fn anchor(digits: &str) -> DocAnchor {
    DocAnchor::try_from(digits.to_owned()).unwrap()
}

fn text() -> Value {
    json!([{ "type": "text", "text": "Yes.", "marks": [] }])
}

/// Every set of these fields, as `null` where they are left out. `field` is what is refused, or nothing.
fn every_set(fields: &[(&str, Value)], check: impl Fn(&Value, &[&str])) {
    for chosen in 0..1_u32 << fields.len() {
        let mut body = json!({});
        let mut named = Vec::new();
        for (n, (field, value)) in fields.iter().enumerate() {
            let is_chosen = chosen & (1 << n) != 0;
            body[field] = if is_chosen {
                named.push(*field);
                value.clone()
            } else {
                Value::Null
            };
        }
        check(&body, &named);
    }
}

/// What is wrong with the two fields that say what a comment says.
fn wrong_words(named: &[&str]) -> Option<&'static str> {
    match (named.contains(&"markdown"), named.contains(&"text")) {
        (true, true) => Some("text"),
        (false, false) => Some("markdown"),
        (true, false) | (false, true) => None,
    }
}

#[test]
fn a_comment_is_in_a_thread_or_begins_one_about_words_or_about_the_page() {
    let thread = ThreadId::generate();
    let fields = [
        ("markdown", json!("Yes.")),
        ("quote", json!("next Tuesday")),
        ("text", text()),
        ("thread_id", json!(thread)),
    ];
    every_set(&fields, |body, named| {
        let said: AddComment = serde_json::from_value(body.clone()).unwrap();
        let read = Remark::try_from(said);
        let (quote, answers) = (named.contains(&"quote"), named.contains(&"thread_id"));
        let wrong = if quote && answers {
            Some("quote")
        } else {
            wrong_words(named)
        };
        match (read, wrong) {
            (Err(refused), Some(field)) => assert_eq!(refused.field, field, "{body}"),
            (Ok(remark), None) => {
                let on = match (quote, answers) {
                    (true, _) => CommentPlace::Quote("next Tuesday".to_owned().try_into().unwrap()),
                    (false, true) => CommentPlace::Thread(thread),
                    (false, false) => CommentPlace::Page,
                };
                assert_eq!(remark.on, on, "{body}");
                let again = serde_json::to_value(AddComment::from(remark)).unwrap();
                assert_eq!(again.as_object().unwrap().len(), named.len(), "{again}");
            }
            (read, wrong) => panic!("{body}: {read:?}, and not {wrong:?}"),
        }
    });
}

#[test]
fn a_thread_is_about_the_whole_page_or_about_words_of_it() {
    let fields = [
        ("start", json!("000105")),
        ("end", json!("00010b00")),
        ("markdown", json!("Yes.")),
        ("text", text()),
    ];
    every_set(&fields, |body, named| {
        let said: NewThread = serde_json::from_value(body.clone()).unwrap();
        let read = ThreadStart::try_from(said);
        let wrong = match (named.contains(&"start"), named.contains(&"end")) {
            (true, false) => Some("end"),
            (false, true) => Some("start"),
            (true, true) | (false, false) => wrong_words(named),
        };
        match (read, wrong) {
            (Err(refused), Some(field)) => assert_eq!(refused.field, field, "{body}"),
            (Ok(thread), None) => {
                let target = if named.contains(&"start") {
                    ThreadTarget::Text {
                        start: anchor("000105"),
                        end: anchor("00010b00"),
                    }
                } else {
                    ThreadTarget::Page
                };
                assert_eq!(thread.target, target, "{body}");
                let again = serde_json::to_value(NewThread::from(thread)).unwrap();
                assert_eq!(again.as_object().unwrap().len(), named.len(), "{again}");
            }
            (read, wrong) => panic!("{body}: {read:?}, and not {wrong:?}"),
        }
    });
}

#[test]
fn an_answer_says_markdown_or_text() {
    let fields = [("markdown", json!("Yes.")), ("text", text())];
    every_set(&fields, |body, named| {
        let said: CommentInput = serde_json::from_value(body.clone()).unwrap();
        let read = CommentWords::try_from(said);
        let refused = read.as_ref().err().map(|wrong| wrong.field);
        assert_eq!(refused, wrong_words(named), "{body}");
    });
}

#[test]
fn a_quote_has_something_to_see_and_an_end() {
    let read = |text: String| QuotedWords::try_from(text);
    assert!(read("two\nlines".to_owned()).is_ok());
    assert!(read("é".repeat(10_000)).is_ok());
    for wrong in [
        String::new(),
        " \n".to_owned(),
        "a\0".to_owned(),
        "é".repeat(10_001),
    ] {
        assert!(read(wrong).is_err());
    }
}
