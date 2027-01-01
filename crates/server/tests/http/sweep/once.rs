//! Every route that changes something is called twice with one `Change-Key`: the second time nothing changes.
//!
//! The second request is told `already_done`, and what was made if something was. A route where it is not has a
//! line in [`NOT_TOLD`], which says why.

use std::collections::BTreeSet;
use zettel_test_support::{Seen, until_seen};

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use serde_json::Value;
use zettel_api::{ApiErrorCode, ChangeKey};
use zettel_ops::Effect;

use super::world::{Credential, all_rows};
use super::{Case, Origin, Promise, SUCCEEDS_ELSEWHERE, Sweep, rooms};
use crate::support::Answer;

/// What the second request leaves behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Second {
    Nothing,
    ASession,
    /// When it was.
    ATime,
}

/// Routes that take no notice of a key, with the status of the second answer. Setting the server up has its test
/// in `http_rules/once.rs`.
const NOT_TOLD: [(&str, StatusCode, Second); 7] = [
    // Whoever signs in is known only afterwards. The one before is a session that nobody holds.
    ("POST /api/auth/login", StatusCode::OK, Second::ASession),
    // Signed out is signed out.
    (
        "POST /api/auth/logout",
        StatusCode::NO_CONTENT,
        Second::Nothing,
    ),
    // The question is dropped, and stays so. There is no transaction.
    (
        "DELETE /api/auth/connect",
        StatusCode::NO_CONTENT,
        Second::Nothing,
    ),
    // Whoever brings a code is only known afterwards, as when they sign in. A code is worth one try, so the second
    // one gets nothing, and neither does the first one here.
    (
        "POST /api/auth/app/session",
        StatusCode::OK,
        Second::Nothing,
    ),
    // Two visits within a minute are one. There is no transaction.
    (
        "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit",
        StatusCode::NO_CONTENT,
        Second::ATime,
    ),
    // One runs at a time, and what it finds out is the same twice.
    (
        "POST /api/admin/assistant/connections/{connection_id}/check",
        StatusCode::NO_CONTENT,
        Second::Nothing,
    ),
    // The same of a model for search: the second trial takes the place of the first. There is no transaction.
    (
        "POST /api/admin/meaning/trial",
        StatusCode::OK,
        Second::Nothing,
    ),
];

/// Its link takes the place of the one before, and has no id.
const MAKE_NOTHING_WITH_AN_ID: [&str; 1] = ["POST /api/admin/users/{user_id}/reset-link"];

/// Whether the case changes something, in the world of the sweep.
fn is_a_change(case: &Case, promise: &Promise) -> bool {
    let is_elsewhere = SUCCEEDS_ELSEWHERE.contains(&case.op);
    let changes = promise.operation.is_some() && promise.effect() != Some(Effect::Read);
    !is_elsewhere && changes && !case.op.starts_with(Method::GET.as_str())
}

/// Whether it stores the name of the change together with it, which the routes of [`NOT_TOLD`] do not.
pub(super) fn is_named(case: &Case, promise: &Promise) -> bool {
    is_a_change(case, promise) && NOT_TOLD.iter().all(|(op, ..)| *op != case.op)
}

pub(super) async fn check(origin: &Origin, case: &Case, promise: &Promise) -> Result<()> {
    if !is_a_change(case, promise) {
        return Ok(());
    }
    let sweep = Sweep::new(origin, case, promise).await?;
    let checked = twice(&sweep).await;
    sweep.db.close().await?;
    checked.context("twice with one key")
}

async fn twice(sweep: &Sweep<'_>) -> Result<()> {
    let caller = sweep.caller().await?;
    let key = ChangeKey::generate();
    let first = send(sweep, &caller, key).await?;
    let went_through = first.status == sweep.case.success;
    ensure!(went_through, "the first one failed: {first:?}");
    rooms::until_settled(&sweep.app, &sweep.db).await?;
    let before = all_rows(&sweep.db).await?;
    let second = send(sweep, &caller, key).await?;
    rooms::until_settled(&sweep.app, &sweep.db).await?;
    let after = all_rows(&sweep.db).await?;
    let line = NOT_TOLD.iter().find(|(op, ..)| *op == sweep.case.op);
    if let Some((_, status, then)) = line {
        let is_as_said = second.status == *status;
        ensure!(is_as_said, "not as `NOT_TOLD` says: {second:?}");
        let is_same = before == after;
        ensure!(is_same == (*then == Second::Nothing), "it leaves {then:?}");
        return Ok(());
    }
    ensure!(
        second.refused_as()? == (409, ApiErrorCode::AlreadyDone),
        "it was not told that this is done: {second:?}"
    );
    // What a second upload had stored goes a moment after its answer.
    until_seen("the second one has changed nothing", async || {
        let new = left_behind(&before, &all_rows(&sweep.db).await?)?;
        Ok(if new.is_empty() {
            Seen::Yes(())
        } else {
            Seen::NotYet(format!("it changed {new:?}"))
        })
    })
    .await?;
    let made = second.error()?.made;
    if first.status == StatusCode::CREATED && !MAKE_NOTHING_WITH_AN_ID.contains(&sweep.case.op) {
        let made = made.context("it does not say what was made")?;
        let id = made.id().to_string();
        let is_shown = String::from_utf8_lossy(&first.body).contains(&id);
        ensure!(is_shown, "{made:?} is not in {first:?}");
    }
    Ok(())
}

/// The rows that differ, but for bytes that belong to no file, count for nothing and wait to be deleted.
fn left_behind(before: &BTreeSet<String>, after: &BTreeSet<String>) -> Result<Vec<String>> {
    let mut changed: Vec<_> = after.symmetric_difference(before).cloned().collect();
    let on_their_way_out: Vec<_> = (changed.iter())
        .filter_map(|row| row.strip_prefix("dropped_blobs "))
        .map(|row| Ok(serde_json::from_str::<Value>(row)?["blob_id"].to_string()))
        .collect::<Result<_>>()?;
    changed.retain(|row| !on_their_way_out.iter().any(|blob| row.contains(blob)));
    Ok(changed)
}

async fn send(sweep: &Sweep<'_>, caller: &Credential, key: ChangeKey) -> Result<Answer> {
    let call = caller.add_to(sweep.call(&sweep.params())?);
    call.key(key).send().await
}

/// A line that is of no use any more would hide a route that forgets the key.
#[test]
fn every_exception_is_a_route() -> Result<()> {
    let promises = super::promises()?;
    for (op, ..) in NOT_TOLD {
        assert!(promises.contains_key(op), "{op}");
    }
    for op in MAKE_NOTHING_WITH_AN_ID {
        assert!(promises.contains_key(op));
    }
    Ok(())
}
