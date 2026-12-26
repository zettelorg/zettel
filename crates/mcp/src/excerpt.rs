//! Long lists in pieces. A client puts what a tool answers before its model, or writes it to a file if there is
//! too much of it, and 5,000 pages are too much for both.

use serde_json::{Value, json};
use zettel_ops::{Answer, Effect, Operation, Shape};

use crate::failure::{Failure, ToolProblem};

/// The most characters of a list in one answer.
const MOST: usize = 40_000;

/// The argument that asks for the rest.
pub(crate) const CONTINUE: &str = "continue";

/// The field of an answer that has the list, for a tool that only reads one.
pub(crate) fn list_in(route: &Operation) -> Option<String> {
    if route.effect != Effect::Read {
        return None;
    }
    match &route.answer {
        Answer::Json(Shape::List(_)) => Some("items".to_owned()),
        Answer::Json(Shape::Part { items, .. }) => Some(items.clone()),
        Answer::Json(Shape::One(_))
        | Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Socket
        | Answer::Redirect => None,
    }
}

pub(crate) fn argument() -> Value {
    json!({
        "type": "string",
        "maxLength": 40,
        "description": "For the rest of an answer that was cut: what its `more` says, with all other arguments as before",
    })
}

/// The part of `answer` after what `from` says, or its beginning. Only `list` is cut, after a whole item.
pub(crate) fn cut(mut answer: Value, list: &str, from: Option<&Value>) -> Result<Value, Failure> {
    let Some(items) = answer.get_mut(list).and_then(Value::as_array_mut) else {
        return Ok(answer);
    };
    let texts: Vec<String> = items.iter().map(Value::to_string).collect();
    let version = fingerprint(&texts);
    let start = match from {
        None => 0,
        Some(from) => start(from, version, texts.len())?,
    };
    let mut size = 0;
    let fitting = texts.iter().skip(start).take_while(|text| {
        size += text.chars().count();
        size <= MOST
    });
    // At least one, however long it is, or there would be no end.
    let end = texts.len().min(start + fitting.count().max(1));
    let all = texts.len();
    items.truncate(end);
    items.drain(..start);
    if let (true, Some(fields)) = (end < all, answer.as_object_mut()) {
        // It is for what comes after all of this.
        fields.remove("next");
        fields.insert("more".to_owned(), format!("{end}:{version:016x}").into());
        let note = format!(
            "This is a part of a long answer: {} to {end} of {all}. For the rest, call again with `continue` \
             set to what `more` says.",
            start + 1
        );
        fields.insert("note".to_owned(), note.into());
    }
    Ok(answer)
}

fn start(from: &Value, version: u64, all: usize) -> Result<usize, Failure> {
    let read = |from: &str| {
        let (start, seen) = from.split_once(':')?;
        Some((
            start.parse::<usize>().ok()?,
            u64::from_str_radix(seen, 16).ok()?,
        ))
    };
    let Some((start, seen)) = from.as_str().and_then(read) else {
        let message = "`continue` has to be what `more` of an earlier answer says";
        return Err(Failure::bad_request(message, CONTINUE));
    };
    if seen != version || start >= all {
        let message = "this has changed since the first part: ask for it from the beginning";
        return Err(Failure::new(ToolProblem::ChangedMeanwhile, message));
    }
    Ok(start)
}

/// FNV-1a, which is the same in every release and process.
fn fingerprint(texts: &[String]) -> u64 {
    let bytes = texts.iter().flat_map(|text| text.bytes().chain([0]));
    bytes.fold(0xcbf2_9ce4_8422_2325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pages(count: usize) -> Value {
        let pages = (0..count).map(|n| json!({ "id": n, "title": "ä".repeat(90) }));
        json!({ "pages": pages.collect::<Vec<_>>(), "next": "x" })
    }

    #[test]
    fn a_short_answer_is_left_as_it_is() {
        assert_eq!(cut(pages(100), "pages", None).unwrap(), pages(100));
        assert_eq!(
            cut(json!({ "a": 1 }), "pages", None).unwrap(),
            json!({ "a": 1 })
        );
    }

    #[test]
    fn all_parts_together_are_the_whole() {
        let whole = pages(1234);
        let (mut found, mut from, mut parts) = (Vec::new(), None, 0);
        loop {
            let part = cut(whole.clone(), "pages", from.as_ref()).unwrap();
            assert!(part.to_string().chars().count() < MOST + 2000);
            found.extend(part["pages"].as_array().unwrap().clone());
            parts += 1;
            if part["more"].is_null() {
                assert_eq!(part["next"], "x", "the last one says how the route goes on");
                break;
            }
            assert!(
                part["next"].is_null(),
                "it would leave out what is missing here"
            );
            assert!(part["note"].as_str().unwrap().contains("of 1234"));
            from = Some(part["more"].clone());
        }
        assert_eq!(&found, whole["pages"].as_array().unwrap());
        assert!(parts > 2, "{parts}");
    }

    #[test]
    fn a_list_that_has_changed_is_read_anew() {
        let more = cut(pages(1000), "pages", None).unwrap()["more"].take();
        let code = |answer: Value, from: Value| {
            let failure = cut(answer, "pages", Some(&from)).unwrap_err();
            failure.code().to_owned()
        };
        assert_eq!(code(pages(1001), more), "changed_meanwhile");
        for wrong in [json!(7), json!(""), json!("a:b"), json!("7"), json!("-1:0")] {
            assert_eq!(code(pages(1000), wrong), "bad_request");
        }
        // One item that is longer than a whole answer may be.
        let long = json!({ "pages": ["x".repeat(MOST + 1), "y"] });
        assert_eq!(
            cut(long, "pages", None).unwrap()["pages"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
    }
}
