//! The same changes as [`super::writer`] makes, made by an AI assistant whose person says yes to all.

use anyhow::{Result, anyhow};
use serde_json::{Value, json};
use zettel_api::{PageId, ParentRef};
use zettel_e2e::{Assistant, CallError, Told};

use super::book::{Book, Change};

/// The tool for a change, and what it is called with. `top` is the space of the writer. `None` for a file, whose
/// bytes a tool cannot send.
pub(super) fn call(book: &Book, top: ParentRef, change: Change) -> Option<(&'static str, Value)> {
    let place = |below: Option<u32>| match below {
        Some(page) => ParentRef::Page {
            page_id: book.id(page),
        },
        None => top,
    };
    let title = book.next_title();
    let only = |page| json!({ "page_id": book.id(page) });
    Some(match change {
        Change::Write { below } => (
            "create_page",
            json!({ "parent": place(below), "order": { "to": "last" }, "title": title }),
        ),
        Change::Rename(page) => (
            "change_page",
            json!({ "page_id": book.id(page), "body": { "edit": "set_title", "title": title } }),
        ),
        Change::Move { page, below } => (
            "move_page_changing_access",
            json!({ "page_id": book.id(page), "parent": place(below), "order": { "to": "first" } }),
        ),
        Change::Restrict(page) => (
            "restrict_page",
            json!({ "page_id": book.id(page), "keep": "only_me" }),
        ),
        Change::Inherit(page) => ("inherit_page_access", only(page)),
        Change::Trash(page) => ("trash_page", only(page)),
        Change::Restore(page) => (
            "restore_page",
            json!({ "page_id": book.id(page), "body": { "to": "original" } }),
        ),
        Change::Delete(page) => ("delete_page", only(page)),
        Change::Duplicate(page) => (
            "duplicate_page",
            json!({ "page_id": book.id(page), "subpages": "all" }),
        ),
        Change::MakeGroup => ("create_group", json!({ "name": title })),
        Change::Upload(_) => return None,
    })
}

/// Makes the change with what [`call`] gave. The id of the page that is new with it.
pub(super) async fn send(
    assistant: &Assistant,
    change: Change,
    (tool, arguments): (&'static str, Value),
) -> Result<Option<PageId>, CallError> {
    match assistant.call_with_a_yes(tool, arguments).await? {
        Told::Done(made) => {
            let is_new = matches!(change, Change::Write { .. });
            Ok(is_new.then(|| new_page(&made)).transpose()?)
        }
        Told::Refused(why) => Err(match serde_json::from_value(why.clone()) {
            Ok(body) => CallError::Refused(body),
            Err(_) => anyhow!("{tool} answers {why}").into(),
        }),
        Told::Nothing(why) => Err(CallError::Lost(anyhow!(why))),
    }
}

fn new_page(made: &Value) -> Result<PageId> {
    let id = made.pointer("/node/id").or(made.get("id"));
    let id = id.ok_or_else(|| anyhow!("no page in {made}"))?;
    Ok(serde_json::from_value(id.clone())?)
}
