use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

/// What a client gets, made in the way that takes the memory: from a tree of values.
fn of_a_tree(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let mut fields: Vec<_> = fields.iter().collect();
            fields.sort_by_key(|(name, _)| *name);
            let fields = fields.into_iter().map(|(name, value)| {
                format!(
                    "{}:{}",
                    of_a_tree(&Value::from(name.as_str())),
                    of_a_tree(value)
                )
            });
            format!("{{{}}}", fields.collect::<Vec<_>>().join(","))
        }
        Value::Array(items) => {
            let items = items.iter().map(of_a_tree);
            format!("[{}]", items.collect::<Vec<_>>().join(","))
        }
        Value::String(text) => {
            let shown = text.chars().map(|c| match u32::from(c) {
                hidden @ (0xe0000..=0xe007f | 0xe0100..=0xe01ef) => format!("‹U+{hidden:04X}›"),
                _ => c.to_string(),
            });
            Value::from(shown.collect::<String>()).to_string()
        }
        Value::Null | Value::Bool(_) | Value::Number(_) => value.to_string(),
    }
}

/// As the routes write it, and what comes out of it.
fn written(json: &str) -> String {
    let pieces: Vec<Bytes> = Writer::new(json.to_owned().into()).collect();
    for piece in &pieces {
        assert!(piece.len() < 5 * PIECE, "{}", piece.len());
    }
    let all = String::from_utf8(pieces.concat()).unwrap();
    let mut length = Length::default();
    length.add(json.as_bytes());
    let text: Vec<Bytes> = pieces.iter().map(|piece| as_text(piece)).collect();
    let text = String::from_utf8(text.concat()).unwrap();
    assert_eq!(format!("\"{text}\""), Value::from(all.as_str()).to_string());
    let expected = Length {
        plain: all.len(),
        as_text: text.len(),
    };
    assert_eq!(length, expected);
    all
}

fn texts() -> impl Strategy<Value = String> {
    let signs = prop::sample::select(vec![
        '"',
        '\\',
        ',',
        ':',
        '{',
        '}',
        '[',
        ']',
        ' ',
        '\n',
        '\u{1}',
        'a',
        'ä',
        '日',
        '🌻',
        '\u{e0041}',
        '\u{e01ef}',
        '\u{f0000}',
    ]);
    prop::collection::vec(signs, 0..12).prop_map(String::from_iter)
}

fn values() -> impl Strategy<Value = Value> {
    let plain = prop_oneof![
        Just(json!(null)),
        any::<bool>().prop_map(Value::from),
        any::<i32>().prop_map(Value::from),
        texts().prop_map(Value::from),
    ];
    plain.prop_recursive(5, 60, 6, |inner| {
        let names = "[a-c_]{1,3}";
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
            prop::collection::vec((names, inner), 0..6)
                .prop_map(|fields| Value::Object(fields.into_iter().collect())),
        ]
    })
}

proptest! {
    #[test]
    fn a_client_gets_what_a_tree_of_it_would_say(value in values()) {
        let json = value.to_string();
        prop_assert!(is_compact(json.as_bytes()));
        prop_assert_eq!(written(&json), of_a_tree(&value));
    }
}

#[test]
fn fields_come_by_their_names_at_every_depth() {
    assert_eq!(
        written(r#"{"b":[{"ab":1,"a":{"d":[],"c":{}}}],"a":"b"}"#),
        r#"{"a":"b","b":[{"a":{"c":{},"d":[]},"ab":1}]}"#
    );
}

/// A page can be one text of many megabytes, and none of its characters may be cut in two.
#[test]
fn a_long_text_comes_in_pieces() {
    for text in ["ä", "a🌻", "日\"", "\u{e0041}b", "\\"] {
        let long = json!({ "text": text.repeat(2 * PIECE), "a": 1 });
        assert_eq!(written(&long.to_string()), of_a_tree(&long), "{text:?}");
    }
}

#[test]
fn what_no_route_writes_is_noticed_before_it_is_sent() {
    for (json, expected) in [
        (r#"{"a":[1,"b c\" "]}"#, true),
        (r#"{"a": 1}"#, false),
        ("[1,\n2]", false),
        ("[1]\t", false),
        (r#"["a"#, false),
    ] {
        assert_eq!(is_compact(json.as_bytes()), expected, "{json}");
    }
}
