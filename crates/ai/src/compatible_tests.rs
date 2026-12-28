use super::*;

fn read_all(events: &[&str]) -> Result<Answer, Broken> {
    let mut reading = Reading::default();
    for event in events {
        let taken = reading.take(event);
        taken.map_err(|_failure| Trouble::BadAnswer)?;
    }
    reading.answer()
}

/// As Ollama, vLLM, `OpenRouter` and Azure write them.
#[test]
fn the_dialects_of_several_servers_are_understood() {
    let ready = Answer {
        text: "ready".to_owned(),
        called_the_tool: false,
    };
    for events in [
        // Without `[DONE]`, and with fields that nobody here knows.
        &[
            r#"{"id":"1","object":"chat.completion.chunk","system_fingerprint":"fp","choices":[{"index":0,"delta":{"role":"assistant","content":"ready"},"finish_reason":"stop"}]}"#,
        ][..],
        // Azure begins without a choice, and ends with the usage alone.
        &[
            r#"{"choices":[],"prompt_filter_results":[]}"#,
            r#"{"choices":[{"delta":{"content":"rea","refusal":null}}]}"#,
            r#"{"choices":[{"delta":{"content":"dy"},"finish_reason":null}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"stop"}]}"#,
            r#"{"choices":[],"usage":{"prompt_tokens":9}}"#,
            "[DONE]",
        ],
        // Thinking has a field of its own.
        &[
            r#"{"choices":[{"delta":{"reasoning_content":"hm","content":null}}],"error":null}"#,
            r#"{"choices":[{"delta":{"content":"ready","tool_calls":null}}]}"#,
            "[DONE]",
        ],
    ] {
        assert_eq!(read_all(events), Ok(ready.clone()), "{events:?}");
    }
    let calls = r#"{"choices":[{"delta":{"tool_calls":[{"function":{"name":"look_up","arguments":""}}]},"finish_reason":"tool_calls"}]}"#;
    assert!(read_all(&[calls]).unwrap().called_the_tool);
    let another = calls.replace("look_up", "delete_everything");
    assert!(!read_all(&[&another]).unwrap().called_the_tool);
}

#[test]
fn half_an_answer_is_none() {
    let begun = r#"{"choices":[{"delta":{"content":"rea"}}]}"#;
    for events in [
        &[][..],
        &[begun],
        &["[DONE]"],
        &["<html>"],
        &[r#"{"error":"no"}"#],
    ] {
        assert_eq!(
            read_all(events),
            Err(Trouble::BadAnswer.into()),
            "{events:?}"
        );
    }
}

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
