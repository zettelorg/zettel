use proptest::prelude::*;

use super::*;
use crate::events::Lines;

fn read_all(events: &[&str]) -> Result<Heard, Broken> {
    let mut reading = Reading::default();
    for event in events {
        let taken = reading.take(event);
        taken.map_err(|_failure| Trouble::BadAnswer)?;
    }
    reading.heard(16_000)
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
        // An empty end with every event, before the real one and after it.
        &[
            r#"{"choices":[{"delta":{"content":""},"finish_reason":""}]}"#,
            r#"{"choices":[{"delta":{"content":"<think>hm</think>rea"},"finish_reason":""}]}"#,
            r#"{"choices":[{"delta":{"content":"dy"},"finish_reason":"stop"}]}"#,
            r#"{"choices":[{"delta":{},"finish_reason":""}]}"#,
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
        &[r#"{"choices":[{"delta":{"content":"rea"},"finish_reason":""}]}"#],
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

    // Without ids: whole ones in one event, the same tool twice, one without arguments before another, and a name that is said
    // in every piece of a call.
    let event = |calls: Value| json!({ "choices": [{ "delta": { "tool_calls": calls }, "finish_reason": "tool_calls" }] });
    let piece = |name: &str, arguments: Value| json!({ "index": 0, "function": { "name": name, "arguments": arguments } });
    let page = |number: u32| format!("{{\"page\":{number}}}");
    for (pieces, calls) in [
        (
            json!([
                piece("read_page", json!(page(3))),
                piece("read_page", json!(page(4)))
            ]),
            vec![
                ("read_page", json!({ "page": 3 })),
                ("read_page", json!({ "page": 4 })),
            ],
        ),
        (
            json!([
                piece("list_tags", json!("")),
                piece("read_page", json!({ "page": 3 }))
            ]),
            vec![
                ("list_tags", json!({})),
                ("read_page", json!({ "page": 3 })),
            ],
        ),
        (
            json!([
                piece("read_page", json!("{\"page\"")),
                piece("read_page", json!(":3}"))
            ]),
            vec![("read_page", json!({ "page": 3 }))],
        ),
    ] {
        let calls = calls.into_iter().enumerate();
        let calls: Vec<_> = calls
            .map(|(place, (name, input))| call(&format!("call_{place}"), name, input))
            .collect();
        for with_place in [true, false] {
            let mut pieces = pieces.clone();
            if !with_place {
                let all = pieces.as_array_mut().unwrap().iter_mut();
                all.for_each(|piece| drop(piece.as_object_mut().unwrap().remove("index")));
            }
            let heard = read_all(&[&event(pieces.clone()).to_string()]).unwrap();
            assert_eq!(heard.calls(), calls, "{pieces}");
        }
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

/// The answer as a provider sends it: each piece of the text and a call in an event of its own.
fn stream(text: &[String], input: &Value) -> String {
    let event = |choice: Value| format!("data: {}\n\n", json!({ "choices": [choice] }));
    let mut all: String = text
        .iter()
        .map(|piece| event(json!({ "delta": { "content": piece } })))
        .collect();
    let arguments = input.to_string();
    let half = arguments.floor_char_boundary(arguments.len() / 2);
    for (id, name, part) in [
        ("a", "search_pages", &arguments[..half]),
        ("", "", &arguments[half..]),
    ] {
        let function = json!({ "name": name, "arguments": part });
        let call = json!({ "index": 0, "id": id, "function": function });
        all += &event(json!({ "delta": { "tool_calls": [call] } }));
    }
    all += &event(json!({ "delta": {}, "finish_reason": "tool_calls" }));
    all + "data: [DONE]\n\n"
}

/// Reads bytes as they arrive, and says what was heard on the way.
fn arrive<'a>(pieces: impl Iterator<Item = &'a [u8]>) -> Result<(String, Heard), Broken> {
    let (mut lines, mut reading) = (Lines::default(), Reading::default());
    let mut heard = String::new();
    let mut take = |reading: &mut Reading, data: String| {
        let new = reading.take(&data);
        heard += &new.map_err(|_failure| Broken::from(Trouble::BadAnswer))?;
        Ok::<_, Broken>(())
    };
    for piece in pieces {
        for data in lines.take(piece)? {
            take(&mut reading, data)?;
        }
    }
    if let Some(data) = lines.end()? {
        take(&mut reading, data)?;
    }
    Ok((heard, reading.heard(16_000)?))
}

proptest! {
    /// A connection cuts an answer wherever it likes, also in the middle of a letter. It is the same answer, and
    /// what was heard piece by piece is all of it. One that ends too early is none, whatever was heard of it.
    #[test]
    fn an_answer_is_the_same_wherever_it_is_cut(
        text in prop::collection::vec("[a-zé \\n<>\\[\\]👩]{0,8}", 0..8),
        words in ".{0,20}",
        sizes in prop::collection::vec(1_usize..40, 1..60),
        end in any::<prop::sample::Index>(),
    ) {
        let input = json!({ "words": words });
        let whole = stream(&text, &input);
        let bytes = whole.as_bytes();
        let mut rest = bytes;
        let mut sizes = sizes.iter().cycle();
        let cut = std::iter::from_fn(|| {
            let size = rest.len().min(*sizes.next()?);
            let (piece, more) = rest.split_at_checked(size)?;
            rest = more;
            (!piece.is_empty()).then_some(piece)
        });
        let (heard, answer) = arrive(cut).unwrap();
        let expected = arrive([bytes].into_iter()).unwrap();
        prop_assert_eq!(&heard, &text.concat());
        prop_assert_eq!(answer.text(), &expected.0);
        prop_assert_eq!(answer.calls(), &[call("a", "search_pages", input)]);

        // Up to the event that says it is over: before it, nobody takes it for an answer.
        let over = whole.find("finish_reason").unwrap();
        let early = &bytes[..end.index(over)];
        prop_assert!(arrive([early].into_iter()).is_err());
    }
}
