use super::*;

fn read_all(events: &[&str]) -> Result<Heard, Broken> {
    let mut reading = Reading::default();
    for event in events {
        let taken = reading.take(event);
        taken.map_err(|_failure| Trouble::BadAnswer)?;
    }
    reading.heard()
}

/// As Ollama, vLLM, `OpenRouter` and Azure write them.
#[test]
fn the_dialects_of_several_servers_are_understood() {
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
        // Thinking has a field of its own, or is in the text.
        &[
            r#"{"choices":[{"delta":{"reasoning_content":"hm","content":null}}],"error":null}"#,
            r#"{"choices":[{"delta":{"content":"ready","tool_calls":null}}]}"#,
            "[DONE]",
        ],
        &[
            r#"{"choices":[{"delta":{"content":"<think>hm</th"}}]}"#,
            r#"{"choices":[{"delta":{"content":"ink>ready"},"finish_reason":"stop"}]}"#,
        ],
    ] {
        let heard = read_all(events).unwrap();
        assert_eq!(
            (heard.text(), heard.end),
            ("ready", End::Done),
            "{events:?}"
        );
        assert!(heard.calls().is_empty());
    }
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
        let broken = read_all(events).unwrap_err();
        assert_eq!(broken, Trouble::BadAnswer.into(), "{events:?}");
    }
}

fn call(id: &str, name: &str, input: Value) -> Call {
    Call {
        id: id.to_owned(),
        name: name.to_owned(),
        input,
    }
}

#[test]
fn calls_are_put_together_however_they_come() {
    let read = json!({ "page": 3 });
    let search = json!({ "words": "boiler" });
    let two = [
        call("a", "search_pages", search),
        call("b", "read_page", read.clone()),
    ];
    for events in [
        // In pieces, each with its place.
        &[
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"search_pages","arguments":""}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{\"words\":"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"\"boiler\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":1,"id":"b","function":{"name":"read_page","arguments":"{\"page\":3}"}}]}}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":"tool_calls"}]}"#,
        ][..],
        // Whole, all of them with one place, and with the end of an answer.
        &[
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"a","function":{"name":"search_pages","arguments":"{\"words\":\"boiler\"}"}}]}}]}"#,
            r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"id":"b","function":{"name":"read_page","arguments":"{\"page\":3}"}}]},"finish_reason":"stop"}]}"#,
        ],
        // Without a place, and with arguments that are no text.
        &[
            r#"{"choices":[{"delta":{"tool_calls":[{"id":"a","function":{"name":"search_pages","arguments":{"words":"boiler"}}},{"id":"b","function":{"name":"read_page","arguments":{"page":3}}}]}}]}"#,
            "[DONE]",
        ],
    ] {
        let heard = read_all(events).unwrap();
        assert_eq!(heard.end, End::Calls, "{events:?}");
        assert_eq!(heard.calls(), two, "{events:?}");
    }

    // Without an id it gets one, without arguments it has none, and what is no JSON is nothing.
    let bare = r#"{"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"name":"list_tags"}}]},"finish_reason":"tool_calls"}]}"#;
    assert_eq!(
        read_all(&[bare]).unwrap().calls(),
        [call("call_0", "list_tags", json!({}))]
    );
    let broken = bare.replace(
        r#""name":"list_tags""#,
        r#""name":"list_tags","arguments":"{\"a"#,
    );
    let broken = broken.replace(r#"{\"a"#, r#"{\"a""#);
    assert_eq!(
        read_all(&[&broken]).unwrap().calls(),
        [call("call_0", "list_tags", Value::Null)]
    );
}

#[test]
fn an_answer_says_why_it_ended_and_what_it_took() {
    for (finish, end) in [
        ("stop", End::Done),
        ("length", End::CutOff),
        ("content_filter", End::Declined),
        ("something_new", End::Done),
    ] {
        let event =
            format!(r#"{{"choices":[{{"delta":{{"content":"x"}},"finish_reason":"{finish}"}}]}}"#);
        assert_eq!(read_all(&[&event]).unwrap().end, end, "{finish}");
    }
    let refused = r#"{"choices":[{"delta":{"refusal":"I cannot help."},"finish_reason":"stop"}]}"#;
    assert_eq!(read_all(&[refused]).unwrap().end, End::Declined);

    let usage = r#"{"choices":[],"usage":{"prompt_tokens":1000,"completion_tokens":50,"prompt_tokens_details":{"cached_tokens":900}}}"#;
    let said = r#"{"choices":[{"delta":{"content":"x"},"finish_reason":"stop"}]}"#;
    let used = Used {
        input: 100,
        cached: 900,
        output: 50,
    };
    assert_eq!(read_all(&[said, usage]).unwrap().used, Some(used));
    assert_eq!(read_all(&[said]).unwrap().used, None);
}
