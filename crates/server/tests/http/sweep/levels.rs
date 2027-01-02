//! `x-level`: what somebody has to be able to do with a page or a space, whatever their role.
//!
//! Takes every grant in workspace A away. Then nothing in it exists for the caller, who gets the answer
//! for an id that does not exist, or an empty list, which is not empty once they can see everything. Then
//! it gives them each level that is too low, on
//! every list, and expects `forbidden`.

use std::io::{Cursor, Read as _};

use anyhow::{Context as _, Result, ensure};
use axum::http::StatusCode;
use serde_json::{Map, Value, json};
use zettel_api::{AccessLevel, ApiErrorCode, NotificationList, PageId, Unread};
use zettel_export::Manifest;
use zettel_test_support::fixtures::Actor;

use super::confined::with_page;
use super::world::Credential;
use super::{Case, Origin, Promise, Sweep};
use crate::support::Answer;

/// Only for a route that is written, and says a level.
pub(super) async fn check(origin: &Origin, case: &Case, promise: &Promise) -> Result<()> {
    let Some(needed) = promise.level else {
        return Ok(());
    };
    let sweep = Sweep::new(origin, case, promise).await?;
    let checked = compare(&sweep, needed).await;
    sweep.db.close().await?;
    checked
}

async fn compare(sweep: &Sweep<'_>, needed: AccessLevel) -> Result<()> {
    let caller = sweep.case.caller.actor(&sweep.world).context("no caller")?;
    set_level(sweep, caller, None).await?;
    let hidden = sweep.send_as(&Credential::cookie(caller)).await?;
    if hidden.status == StatusCode::OK {
        ensure!(
            is_empty_list(&hidden.body),
            "it lists what is hidden from the caller: {hidden:?}"
        );
        set_level(sweep, caller, Some(needed)).await?;
        let seen = sweep.send_as(&Credential::cookie(caller)).await?;
        ensure!(
            seen.status == StatusCode::OK && !is_empty_list(&seen.body),
            "it lists nothing to somebody who can see everything: {seen:?}"
        );
        return Ok(());
    }
    if is_about_a_place(&hidden)? {
        return is_nowhere(sweep, caller, &hidden).await;
    }
    ensure!(
        hidden.refused_as()? == (404, ApiErrorCode::NotFound),
        "without any access: {hidden:?}"
    );
    if let Some(unknown) = unknown(sweep, caller).await? {
        ensure!(
            hidden.body == unknown.body,
            "a hidden id can be told from one that does not exist: {hidden:?}, {unknown:?}"
        );
    }
    for level in AccessLevel::ALL {
        if level >= needed {
            break;
        }
        set_level(sweep, caller, Some(level)).await?;
        let who = Credential::cookie(caller);
        let what = format!("with the level {level:?}");
        sweep.refuses(&who, ApiErrorCode::Forbidden, &what).await?;
    }
    Ok(())
}

/// Whether an answer refuses the place where a list goes on. A list that is hidden has none, and an empty answer would say
/// that everything was read.
fn is_about_a_place(answer: &Answer) -> Result<bool> {
    let error = answer.error()?;
    Ok(error.code == ApiErrorCode::BadRequest && error.field.as_deref() == Some("after"))
}

/// Such an answer is that for a list which has never been there, and with the least level there is a list.
async fn is_nowhere(sweep: &Sweep<'_>, caller: &Actor, hidden: &Answer) -> Result<()> {
    let nowhere = with_page(&sweep.world, PageId::generate());
    let call = sweep.call_about(&sweep.params(), &nowhere)?;
    let unknown = Credential::cookie(caller).add_to(call).send().await?;
    ensure!(
        (hidden.status, &hidden.body) == (unknown.status, &unknown.body),
        "a hidden list can be told from one that does not exist: {hidden:?}, {unknown:?}"
    );
    set_level(sweep, caller, sweep.promise.level).await?;
    let seen = sweep.send_as(&Credential::cookie(caller)).await?;
    ensure!(
        seen.status == StatusCode::OK && !is_empty_list(&seen.body),
        "it lists nothing to somebody who can see everything: {seen:?}"
    );
    Ok(())
}

/// Whether the body of an answer is a list without anything in it, such as a search that found nothing, a count of
/// nothing, or an export without a page.
pub(super) fn is_empty_list(body: &[u8]) -> bool {
    match serde_json::from_slice::<Value>(body) {
        // A count of nothing: a number of what is hidden would tell that it is there.
        Ok(found) if found["count"].is_string() => {
            serde_json::from_value::<Unread>(found).is_ok_and(Unread::is_nothing)
        }
        Ok(Value::Object(list)) => is_part_of_nothing(&list),
        Ok(_) => false,
        Err(_) => is_empty_export(body),
    }
}

/// Whether a list is empty, ends here, and says nothing beside that. A field that nobody has decided about here counts as
/// something: it could be the title of what the list is about.
fn is_part_of_nothing(list: &Map<String, Value>) -> bool {
    let is_empty = |value: &Value| value.as_array().is_some_and(Vec::is_empty);
    let has = |name: &str, holds: &dyn Fn(&Value) -> bool| list.get(name).is_some_and(holds);
    let says_nothing = |(name, value): (&String, &Value)| match name.as_str() {
        "items" | "read_as" => is_empty(value),
        "next" => value.is_null(),
        // How far the search index is, and what the workspace allows. Both are the same whatever somebody can open.
        "index" | "allowed" => true,
        // What was typed, as it was read, and how many pages have it.
        "query" => true,
        // No server of the sweep has a model.
        "meaning" => value == "off",
        "complete" => *value == json!({ "counted": "all", "pages": 0 }),
        // What the comments of an inbox name is of pages and people.
        "named" => (value.as_object()).is_some_and(|named| named.values().all(is_empty)),
        _ => false,
    };
    has("items", &is_empty) && has("next", &Value::is_null) && list.iter().all(says_nothing)
}

/// Whether these bytes are an export with what every archive has, and nothing else: no page, and none that is
/// said to be missing.
fn is_empty_export(body: &[u8]) -> bool {
    let Ok(mut archive) = zip::ZipArchive::new(Cursor::new(body)) else {
        return false;
    };
    let ours = ["index.html", "zettel/export.json"];
    let is_bare = (0..archive.len()).all(|number| {
        let entry = archive.by_index(number);
        entry.is_ok_and(|entry| entry.name().is_ok_and(|name| ours.contains(&&*name)))
    });
    let mut manifest = Vec::new();
    let read = archive.by_name("zettel/export.json");
    let read = read.map(|mut entry| entry.read_to_end(&mut manifest).is_ok());
    let manifest = serde_json::from_slice::<Manifest>(&manifest);
    let has_none = manifest.is_ok_and(|it| it.counts.pages == 0 && it.left_out.is_empty());
    is_bare && read.is_ok_and(|read| read) && has_none
}

/// The answer for a page or space that does not exist, if the path names one.
async fn unknown(sweep: &Sweep<'_>, caller: &Actor) -> Result<Option<Answer>> {
    let mut params = sweep.params();
    let place = params
        .iter_mut()
        .find(|(name, _)| matches!(*name, "page_id" | "space_id"));
    let Some((_, id)) = place else {
        return Ok(None);
    };
    *id = PageId::generate().0.to_string();
    let call = Credential::cookie(caller).add_to(sweep.call(&params)?);
    call.send().await.map(Some)
}

/// Makes `level` all that anybody has in workspace A, and only `person` has it.
async fn set_level(sweep: &Sweep<'_>, person: &Actor, level: Option<AccessLevel>) -> Result<()> {
    let workspace = sweep.world.a.id.0.to_string();
    let remove = "DELETE FROM access_grants WHERE workspace_id = $1::uuid";
    sweep.db.run(remove, &[&workspace]).await?;
    let Some(level) = level else {
        return Ok(());
    };
    let (person, level) = (person.id.0.to_string(), level.as_i16().to_string());
    let add = "INSERT INTO access_grants (workspace_id, access_list_id, user_id, level)
               SELECT workspace_id, id, $2::uuid, $3::smallint FROM access_lists
                WHERE workspace_id = $1::uuid";
    let added = sweep.db.run(add, &[&workspace, &person, &level]).await?;
    ensure!(added > 0, "there is no list to be on");
    Ok(())
}

/// A list without a level is not looked at above, so whoever leaves one out has to say so here.
#[test]
fn what_depends_on_access_says_so() -> Result<()> {
    let areas = [
        super::cases_spaces::cases(),
        super::cases_pages::cases(),
        super::cases_tree::cases(),
        super::cases_live::cases(),
        super::cases_bodies::cases(),
        super::cases_versions::cases(),
        super::cases_files::cases(),
        super::cases_exports::cases(),
        super::cases_tags::cases(),
        super::cases_properties::cases(),
        super::cases_rows::cases(),
        super::cases_databases::cases(),
        super::cases_many::cases(),
        super::cases_comments::cases(),
        super::cases_inbox::cases(),
        super::cases_imports::cases(),
        super::cases_search::cases(),
        super::cases_previews::cases(),
    ];
    let promises = super::promises()?;
    let without: Vec<&str> = areas
        .iter()
        .flatten()
        .filter(|case| promises.get(case.op).is_some_and(|p| p.level.is_none()))
        .map(|case| case.op)
        .collect();
    let expected = [
        // Those two are for admins, who need no access to the content.
        "POST /api/workspaces/{workspace_id}/spaces",
        "GET /api/workspaces/{workspace_id}/orphans",
        "POST /api/workspaces/{workspace_id}/orphans/{access_list_id}/takeover",
        // What the socket sends has tests of its own.
        "GET /api/workspaces/{workspace_id}/events",
        // Of an export that the caller has begun: when, and how it ended.
        "GET /api/workspaces/{workspace_id}/export/state",
        // Members see every tag, also without a page. What a guest sees is compared in `leaks`.
        "GET /api/workspaces/{workspace_id}/tags",
        "POST /api/workspaces/{workspace_id}/tags",
        "PATCH /api/workspaces/{workspace_id}/tags/{tag_id}",
        "DELETE /api/workspaces/{workspace_id}/tags/{tag_id}",
        // Members see every property of the workspace, and make one for all. What a guest sees is compared
        // in `leaks`.
        "GET /api/workspaces/{workspace_id}/properties",
        "POST /api/workspaces/{workspace_id}/properties",
        // Of each workspace of the caller by itself, as far as they can open its pages there: `leaks` compares.
        "GET /api/me/unread",
        // An import belongs to whoever made it, and admins see all.
        "GET /api/workspaces/{workspace_id}/imports",
        "POST /api/workspaces/{workspace_id}/imports",
        "GET /api/workspaces/{workspace_id}/imports/{import_id}",
        "DELETE /api/workspaces/{workspace_id}/imports/{import_id}",
        "DELETE /api/workspaces/{workspace_id}/imports/{import_id}/record",
        "GET /api/workspaces/{workspace_id}/imports/{import_id}/items",
        // For admins, and about no page.
        "GET /api/workspaces/{workspace_id}/search/state",
        "POST /api/workspaces/{workspace_id}/search/rebuild",
        // For the admins of the server: how much was fetched, and nothing of any page.
        "GET /api/admin/link-previews",
    ];
    assert_eq!(without, expected);
    Ok(())
}

/// An inbox without a notification that names a page all the same, and one that names a person.
const NAMES_A_PAGE: &str = r#"{"items":[],"next":null,"named":{"people":[],"pages":[{"page_id":"0190b2f0-7c3a-7e4b-9a51-0242ac120001","title":"x"}]}}"#;
const NAMES_SOMEBODY: &str = r#"{"items":[],"next":null,"named":{"people":[{"user_id":"0190b2f0-7c3a-7e4b-9a51-0242ac120001","display_name":"x"}],"pages":[]}}"#;

#[test]
fn an_empty_list_is_recognised() {
    for (body, is_empty) in [
        (r#"{"items":[],"next":null}"#, true),
        (r#"[]"#, false),
        (r#"{"items":[{"id":"x"}],"next":null}"#, false),
        // It says that there is more.
        (r#"{"items":[],"next":"x"}"#, false),
        (
            r#"{"items":[],"read_as":[],"index":{"index":"ready"},"next":null}"#,
            true,
        ),
        // It tells that some page has the word.
        (
            r#"{"items":[],"read_as":[{"typed":"x","words":["y"]}],"index":{"index":"ready"},"next":null}"#,
            false,
        ),
        (
            r#"{"items":[],"next":null,"named":{"people":[],"pages":[]}}"#,
            true,
        ),
        // It says what it is about, or whose it is.
        (
            r#"{"items":[],"next":null,"conversation":{"title":"x"}}"#,
            false,
        ),
        (
            r#"{"items":[],"next":null,"thread":{"quote":"x"},"named":{"people":[],"pages":[]}}"#,
            false,
        ),
        (r#"{"items":[],"next":null,"total":3}"#, false),
        (
            r#"{"items":[],"next":null,"allowed":{"is":"allowed"}}"#,
            true,
        ),
        (r#"{"items":[]}"#, false),
        (r#"{"items":[],"next":null,"named":"x"}"#, false),
        // It names a page, or somebody.
        (NAMES_A_PAGE, false),
        (NAMES_SOMEBODY, false),
        (r#"{"count":"exactly","unread":0}"#, true),
        (r#"{"count":"exactly","unread":1}"#, false),
        (r#"{"count":"more_than","unread":99}"#, false),
        (r#"{"id":"x"}"#, false),
        ("", false),
    ] {
        assert_eq!(is_empty_list(body.as_bytes()), is_empty, "{body}");
    }
    // Both are inboxes as the API writes them, and not empty for their names alone.
    for body in [NAMES_A_PAGE, NAMES_SOMEBODY] {
        let read = serde_json::from_str::<NotificationList>(body);
        assert!(read.is_ok_and(|it| it.items.is_empty()), "{body}");
    }
}
