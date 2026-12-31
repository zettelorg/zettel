//! Long lists in pieces. A client puts what a tool answers before its model, or writes it to a file if there is
//! too much of it, and 5,000 pages are too much for both.
//!
//! A model sees one way for every list: `next` says where it goes on, and is sent as `after`. A list that the API gives in
//! parts is asked for once more, with a smaller `limit`, so `next` is that of the route. One that the API gives as a whole
//! is cut here.

use std::collections::BTreeMap;

use axum::body::Bytes;
use serde_json::value::RawValue;
use serde_json::{Value, json};
use uuid::Uuid;
use zettel_api::MarkdownBody;
use zettel_ops::{AFTER, Answer, Effect, ITEMS, NEXT, Operation, Parts, Shape};

use crate::failure::{Failure, ToolProblem};
use crate::hits;
use crate::reply::Reply;
use crate::tree;

/// The most characters of a list in one answer: as many as a part of a page has.
pub(crate) const MOST: usize = MarkdownBody::PART_CHARS;

/// How a tool gives a list that is too long for one of its answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Long {
    /// The route always gives all of it. So the tool cuts it, and `after` is an argument of its own.
    Cut,
    /// The route is asked for fewer items.
    AskForFewer,
}

/// How the list in the answer of this route is given, for a tool that only reads one.
pub(crate) fn list_in(route: &Operation) -> Option<Long> {
    // A search gives a few pages at a time, and little about each: it is never cut. The tree is a text, and asks for
    // less of itself.
    let is_never_cut = [hits::SEARCH, tree::TREE].contains(&route.id.as_str());
    if route.effect != Effect::Read || is_never_cut {
        return None;
    }
    match &route.answer {
        Answer::Json(Shape::List { parts, .. }) => match parts {
            Parts::Whole => Some(Long::Cut),
            Parts::ByQuery => Some(Long::AskForFewer),
            Parts::ByBody => None,
        },
        Answer::Json(Shape::One(_))
        | Answer::Nothing
        | Answer::Bytes(_)
        | Answer::Events(_)
        | Answer::Socket
        | Answer::Redirect => None,
    }
}

/// The argument `after` of a tool that cuts a list itself.
pub(crate) fn argument() -> Value {
    json!({
        "type": "string",
        "maxLength": 40,
        "description": "The `next` of the answer before, if the list was too long for one; left out for the beginning",
    })
}

/// The items of an answer, if it has a list that can be read.
fn items(json: Option<&Bytes>) -> Option<Vec<&RawValue>> {
    serde_json::from_slice(json?).ok()
}

/// How many of these fit in one answer: at least one, however long it is, or there would be no end.
fn fitting(items: &[&RawValue]) -> usize {
    let mut size = 0;
    let fitting = items.iter().take_while(|item| {
        size += item.get().chars().count();
        size <= MOST
    });
    fitting.count().max(1)
}

/// How many items to ask for instead, if the list in `answer` is too long. That is always less than it has, so there is an
/// end to asking.
pub(crate) fn fewer(answer: &Reply) -> Option<usize> {
    let items = items(answer.get(ITEMS))?;
    Some(fitting(&items)).filter(|fitting| *fitting < items.len())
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

/// The part of `answer` after the item that `from` names, or its beginning. The list is cut after a whole
/// item. Whatever has changed meanwhile, nothing that is still in its place is left out or comes twice.
///
/// Of an item only its place is noted, so a long list takes little beside its bytes.
pub(crate) fn cut(answer: Reply, from: Option<&Value>) -> Result<Reply, Failure> {
    let json = answer.get(ITEMS).cloned();
    let Some(items) = items(json.as_ref()) else {
        return Ok(answer);
    };
    let start = match from {
        None => 0,
        Some(from) => start(from, &items)?,
    };
    let rest = items.get(start..).unwrap_or_default();
    let end = fitting(rest).min(rest.len());
    let (part, is_last) = (rest.get(..end).unwrap_or_default(), end == rest.len());
    let mut answer = answer.with_part(ITEMS, part);
    if !is_last {
        let Some(last) = part.last().and_then(|item| id(item)) else {
            tracing::error!("the items of a long list have no id");
            return Err(Failure::internal());
        };
        answer.insert(NEXT, last);
    }
    Ok(answer)
}

/// How many items come before the rest.
fn start(from: &Value, items: &[&RawValue]) -> Result<usize, Failure> {
    let Some(from) = from.as_str().filter(|from| Uuid::parse_str(from).is_ok()) else {
        let message = "`after` has to be what `next` of an earlier answer says";
        return Err(Failure::bad_request(message, AFTER));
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

    fn reply(answer: &Value) -> Reply {
        Reply::read(&answer.to_string().into()).unwrap()
    }

    /// The same for values.
    fn cut(answer: &Value, from: Option<&Value>) -> Result<Value, Failure> {
        super::cut(reply(answer), from).map(Reply::into_value)
    }

    fn number(n: usize) -> String {
        format!("00000000-0000-7000-8000-{n:012}")
    }

    fn pages(count: usize) -> Value {
        let pages = (0..count).map(|n| json!({ "id": number(n), "title": "ä".repeat(90) }));
        json!({ "items": pages.collect::<Vec<_>>(), "next": null })
    }

    #[test]
    fn a_short_answer_is_left_as_it_is() {
        assert_eq!(cut(&pages(100), None).unwrap(), pages(100));
        assert_eq!(cut(&pages(0), None).unwrap(), pages(0));
        assert_eq!(cut(&json!({ "a": 1 }), None).unwrap(), json!({ "a": 1 }));
        assert_eq!(fewer(&reply(&pages(100))), None);
        assert_eq!(fewer(&reply(&json!({ "a": 1 }))), None);
    }

    /// Somebody writes all the time, before and after the place where the program is.
    #[test]
    fn all_parts_together_are_the_whole_while_it_changes() {
        let whole = pages(1234);
        let (mut found, mut from, mut parts) = (Vec::new(), None, 0);
        loop {
            let mut now = whole.clone();
            now["items"][0]["title"] = json!(format!("for the {parts}. time"));
            let part = cut(&now, from.as_ref()).unwrap();
            assert!(part.to_string().chars().count() < MOST + 2000);
            let ids = part["items"].as_array().unwrap().iter();
            found.extend(ids.map(|page| page["id"].clone()));
            parts += 1;
            if part["next"].is_null() {
                break;
            }
            from = Some(part["next"].clone());
        }
        let all: Vec<_> = (0..1234).map(|n| json!(number(n))).collect();
        assert_eq!(found, all);
        assert!(parts > 2, "{parts}");
    }

    #[test]
    fn a_list_of_ids_goes_on_after_the_last_of_them() {
        let all: Vec<_> = (0..2000).map(number).collect();
        let whole = json!({ "items": all, "next": null });
        let first = cut(&whole, None).unwrap();
        let count = first["items"].as_array().unwrap().len();
        assert_eq!(first["next"], number(count - 1));
        let rest = cut(&whole, Some(&first["next"])).unwrap();
        assert_eq!(rest["items"][0], number(count));
    }

    #[test]
    fn a_part_begins_only_after_something_that_is_there() {
        let code = |from: Value| {
            let failure = cut(&pages(1000), Some(&from)).unwrap_err();
            failure.code().to_owned()
        };
        assert_eq!(code(json!(number(1000))), "changed_meanwhile");
        for wrong in [json!(7), json!(""), json!("7"), json!("7:00ff")] {
            assert_eq!(code(wrong), "bad_request");
        }
        // One item that is longer than a whole answer may be.
        let long =
            json!({ "items": [{ "id": number(1), "x": "x".repeat(MOST) }, { "id": number(2) }] });
        let part = cut(&long, None).unwrap();
        assert_eq!(part["items"].as_array().unwrap().len(), 1);
        assert_eq!(part["next"], number(1));
        assert_eq!(fewer(&reply(&long)), Some(1));
    }

    /// Or a tool would ask the same again for ever.
    #[test]
    fn whoever_asks_for_fewer_gets_to_an_end() {
        let count = fewer(&reply(&pages(1000))).unwrap();
        assert!((1..1000).contains(&count), "{count}");
        assert_eq!(fewer(&reply(&pages(count))), None);
        assert_eq!(fewer(&reply(&pages(1))), None);
    }
}
