//! Long lists in pieces. A client puts what a tool answers before its model, or writes it to a file if there is
//! too much of it, and 5,000 pages are too much for both.

use std::collections::BTreeMap;

use serde_json::value::RawValue;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::MarkdownBody;
use zettel_ops::{Answer, Effect, Operation, Shape};

use crate::failure::{Failure, ToolProblem};
use crate::hits;
use crate::reply::Reply;
use crate::tree;

/// The most characters of a list in one answer: as many as a part of a page has.
pub(crate) const MOST: usize = MarkdownBody::PART_CHARS;

/// The argument that asks for the rest.
pub(crate) const CONTINUE: &str = "continue";

/// The field of an answer that has the list, for a tool that only reads one.
pub(crate) fn list_in(route: &Operation) -> Option<String> {
    // A search gives a few pages at a time, and little about each: it is never cut. The tree is a text, and asks for
    // less of itself.
    let is_never_cut = [hits::SEARCH, tree::TREE].contains(&route.id.as_str());
    if route.effect != Effect::Read || is_never_cut {
        return None;
    }
    match &route.answer {
        Answer::Json(Shape::List(_)) => Some("items".to_owned()),
        Answer::Json(Shape::Part { items, .. }) => Some(items.clone()),
        Answer::Json(Shape::One(_))
        | Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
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

/// What an item of a list is called by, in all lists that a tool has.
pub(crate) const IDS: [&str; 3] = ["id", "page_id", "user_id"];

/// A list may also be one of ids alone.
fn id(item: &RawValue) -> Option<String> {
    let text = |json: &RawValue| serde_json::from_str::<String>(json.get()).ok();
    let named = || {
        let fields: BTreeMap<&str, &RawValue> = serde_json::from_str(item.get()).ok()?;
        IDS.into_iter().find_map(|name| text(fields.get(name)?))
    };
    text(item).or_else(named)
}

/// The part of `answer` after the item that `from` names, or its beginning. Only `list` is cut, after a whole
/// item. Whatever has changed meanwhile, nothing that is still in its place is left out or comes twice.
///
/// Of an item only its place is noted, so a long list takes little beside its bytes.
pub(crate) fn cut(answer: Reply, list: &str, from: Option<&Value>) -> Result<Reply, Failure> {
    let Some(json) = answer.get(list).cloned() else {
        return Ok(answer);
    };
    let Ok(items) = serde_json::from_slice::<Vec<&RawValue>>(&json) else {
        return Ok(answer);
    };
    let start = match from {
        None => 0,
        Some(from) => start(from, &items)?,
    };
    let mut size = 0;
    let fitting = items.iter().skip(start).take_while(|item| {
        size += item.get().chars().count();
        size <= MOST
    });
    let all = items.len();
    // At least one, however long it is, or there would be no end.
    let end = all.min(start + fitting.count().max(1));
    let part = items.get(start..end).unwrap_or_default();
    let mut answer = answer.with_part(list, part);
    if end < all {
        let Some(last) = part.last().and_then(|item| id(item)) else {
            tracing::error!(list, "the items of a long list have no id");
            return Err(Failure::internal());
        };
        // It is for what comes after all of this.
        answer.remove("next");
        answer.insert("more", last);
        let note = format!(
            "This is a part of a long answer: {} to {end} of {all}. For the rest, call again with `continue` \
             set to what `more` says.",
            start + 1
        );
        answer.insert("note", note);
    }
    Ok(answer)
}

/// How many items come before the rest.
fn start(from: &Value, items: &[&RawValue]) -> Result<usize, Failure> {
    let Some(from) = from.as_str().filter(|from| Uuid::parse_str(from).is_ok()) else {
        let message = "`continue` has to be what `more` of an earlier answer says";
        return Err(Failure::bad_request(message, CONTINUE));
    };
    let last = items
        .iter()
        .position(|item| id(item).as_deref() == Some(from));
    last.map(|last| last + 1).ok_or_else(|| {
        let message = "the last item of the part before is gone: ask from the beginning";
        Failure::new(ToolProblem::ChangedMeanwhile, message)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same for values.
    fn cut(answer: Value, list: &str, from: Option<&Value>) -> Result<Value, Failure> {
        let answer = Reply::read(&answer.to_string().into()).unwrap();
        super::cut(answer, list, from).map(Reply::into_value)
    }

    fn number(n: usize) -> String {
        format!("00000000-0000-7000-8000-{n:012}")
    }

    fn pages(count: usize) -> Value {
        let pages = (0..count).map(|n| json!({ "id": number(n), "title": "ä".repeat(90) }));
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

    /// Somebody writes all the time, before and after the place where the program is.
    #[test]
    fn all_parts_together_are_the_whole_while_it_changes() {
        let whole = pages(1234);
        let (mut found, mut from, mut parts) = (Vec::new(), None, 0);
        loop {
            let mut now = whole.clone();
            now["pages"][0]["title"] = json!(format!("for the {parts}. time"));
            let part = cut(now, "pages", from.as_ref()).unwrap();
            assert!(part.to_string().chars().count() < MOST + 2000);
            let ids = part["pages"].as_array().unwrap().iter();
            found.extend(ids.map(|page| page["id"].clone()));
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
        let all: Vec<_> = (0..1234).map(|n| json!(number(n))).collect();
        assert_eq!(found, all);
        assert!(parts > 2, "{parts}");
    }

    #[test]
    fn a_list_of_ids_goes_on_after_the_last_of_them() {
        let all: Vec<_> = (0..2000).map(number).collect();
        let whole = || json!({ "items": all });
        let first = cut(whole(), "items", None).unwrap();
        let count = first["items"].as_array().unwrap().len();
        assert_eq!(first["more"], number(count - 1));
        let rest = cut(whole(), "items", Some(&first["more"])).unwrap();
        assert_eq!(rest["items"][0], number(count));
    }

    #[test]
    fn a_part_begins_only_after_something_that_is_there() {
        let code = |from: Value| {
            let failure = cut(pages(1000), "pages", Some(&from)).unwrap_err();
            failure.code().to_owned()
        };
        assert_eq!(code(json!(number(1000))), "changed_meanwhile");
        for wrong in [json!(7), json!(""), json!("7"), json!("7:00ff")] {
            assert_eq!(code(wrong), "bad_request");
        }
        // One item that is longer than a whole answer may be.
        let long =
            json!({ "pages": [{ "id": number(1), "x": "x".repeat(MOST) }, { "id": number(2) }] });
        let part = cut(long, "pages", None).unwrap();
        assert_eq!(part["pages"].as_array().unwrap().len(), 1);
        assert_eq!(part["more"], number(1));
    }
}
