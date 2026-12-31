//! The same changes as [`super::writer`] makes, made by an AI assistant.

use anyhow::{Result, anyhow};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use zettel_api::ParentRef;
use zettel_e2e::{Assistant, CallError, Told};

use super::book::{Book, Change, Made, TagChange, line_of, with_a_file};

/// The tool for a change, and what it is called with. `top` is the space of the writer. `None` for what only the person
/// can do themselves: a file, whose bytes a tool cannot send, and whatever may make a page public. And for a version, which
/// has to be looked for first.
pub(super) fn call(book: &Book, top: ParentRef, change: Change) -> Option<(&'static str, Value)> {
    let place = |below: Option<u32>| match below {
        Some(page) => ParentRef::Page {
            page_id: book.id(page),
        },
        None => top,
    };
    let is_for_a_person = if let Change::Move { below, .. } = change {
        book.is_public_at(below)
    } else if let Change::Inherit(page) | Change::Restore(page) = change {
        book.is_below_public(page)
    } else {
        false
    };
    if is_for_a_person {
        return None;
    }
    let title = book.next_title();
    let only = |page| json!({ "page_id": book.id(page) });
    let these = |page| json!({ "page_ids": [book.id(page)] });
    let on_page =
        |page, how: &str, tag| json!({ "page_ids": [book.id(page)], how: [book.tag_name(tag)] });
    Some(match change {
        Change::Write { below } => (
            "create_page",
            placed(place(below), json!({ "title": title })),
        ),
        Change::WriteWithFile { below } => {
            let mut new = with_a_file(&title);
            new["title"] = json!(title);
            ("create_page", placed(place(Some(below)), new))
        }
        Change::Rename(page) => (
            "change_page",
            json!({ "page_id": book.id(page), "title": title }),
        ),
        Change::Move { page, below } => (
            "move_pages",
            placed(
                place(below),
                json!({ "page_ids": [book.id(page)], "position": "first" }),
            ),
        ),
        Change::Restrict(page) => (
            "restrict_page",
            json!({ "page_id": book.id(page), "keep": "only_me" }),
        ),
        Change::Inherit(page) => ("inherit_page_access", only(page)),
        Change::Trash(page) => ("trash_pages", these(page)),
        Change::Restore(page) => ("restore_pages", these(page)),
        Change::Delete(page) => ("delete_page", only(page)),
        Change::Duplicate(page) => (
            "duplicate_page",
            json!({ "page_id": book.id(page), "subpages": "all" }),
        ),
        Change::MakeGroup => ("create_group", json!({ "name": title })),
        Change::Tag(TagChange::Make) => ("create_tag", json!({ "name": title, "color": "blue" })),
        Change::Tag(TagChange::Rename(tag)) => (
            "change_tag",
            json!({ "tag_id": book.tag_id(tag), "name": title }),
        ),
        Change::Tag(TagChange::Delete(tag)) => {
            ("delete_tag", json!({ "tag_id": book.tag_id(tag) }))
        }
        Change::Tag(TagChange::Put { page, tag }) => ("tag_pages", on_page(page, "add", tag)),
        Change::Tag(TagChange::TakeOff { page, tag }) => {
            ("tag_pages", on_page(page, "remove", tag))
        }
        Change::Text(page) => {
            let line = line_of(&title);
            (
                "write_page",
                json!({ "page_id": book.id(page), "mode": "append", "markdown": line }),
            )
        }
        // Those tools are found and run by another one, which a journey of its own does.
        Change::Database(_) => return None,
        // No program may publish a page or take that back, or say anything about another assistant or about the server. A
        // comment here mentions a person whom only the writer knows.
        Change::Comment(_)
        | Change::CommentWords(_)
        | Change::Uncomment(_)
        | Change::Upload(_)
        | Change::NameVersion(_)
        | Change::Publish(_)
        | Change::TakeBack(_)
        | Change::Assistant(_)
        | Change::Rules(_) => {
            return None;
        }
    })
}

/// These arguments, and what a page goes into.
fn placed(parent: ParentRef, mut arguments: Value) -> Value {
    let (name, id) = match parent {
        ParentRef::Space { space_id } => ("space_id", json!(space_id)),
        ParentRef::Page { page_id } => ("parent_page_id", json!(page_id)),
    };
    arguments[name] = id;
    arguments
}

/// Makes the change with what [`call`] gave, and says what is new with it.
pub(super) async fn send(
    assistant: &Assistant,
    change: Change,
    (tool, arguments): (&'static str, Value),
) -> Result<Option<Made>, CallError> {
    match assistant.call(tool, arguments).await? {
        Told::Done(made) => {
            // Everything else answers with nothing new, or with something that nobody goes on with.
            let is_page = matches!(change, Change::Write { .. } | Change::WriteWithFile { .. });
            Ok(if is_page {
                Some(Made::Page(new_id(&made)?))
            } else if matches!(change, Change::Tag(TagChange::Make)) {
                Some(Made::Tag(new_id(&made)?))
            } else {
                None
            })
        }
        Told::Refused(why) => Err(match serde_json::from_value(why.clone()) {
            Ok(body) => CallError::Refused(body),
            Err(_) => anyhow!("{tool} answers {why}").into(),
        }),
        Told::Nothing(why) => Err(CallError::Lost(anyhow!(why))),
    }
}

fn new_id<T: DeserializeOwned>(made: &Value) -> Result<T> {
    let id = made.get("id");
    // The change was sent more than once, and the first answer got lost.
    let id = id.or(made.pointer("/made/page_id"));
    let id = id.or(made.pointer("/made/tag_id"));
    let id = id.ok_or_else(|| anyhow!("no id in {made}"))?;
    Ok(serde_json::from_value(id.clone())?)
}
