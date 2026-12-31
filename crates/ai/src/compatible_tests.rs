use serde_json::json;

use super::*;

#[test]
fn a_refusal_has_its_words_in_one_of_three_places() {
    for (refusal, words) in [
        (json!({ "error": { "message": "no" } }), Some("no")),
        (json!({ "error": "no" }), Some("no")),
        (json!({ "message": "no" }), Some("no")),
        (json!({ "detail": ["no"] }), None),
        (json!("no"), None),
        (Value::Null, None),
    ] {
        assert_eq!(message(&refusal), words, "{refusal}");
    }
}

#[test]
fn how_much_a_model_reads_is_a_number_or_nothing() {
    for (value, expected) in [
        (json!(131_072), Some(131_072)),
        (json!("8192"), Some(8192)),
        (json!(0), None),
        (json!(-1), None),
        (json!(u64::MAX), None),
        (json!("much"), None),
        (json!({}), None),
    ] {
        assert_eq!(tokens(&value), expected, "{value}");
    }
}
