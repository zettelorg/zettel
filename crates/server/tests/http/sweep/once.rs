//! Every route that changes something is called twice with one `Change-Key`: the second time nothing changes.
//!
//! The second request is told `already_done`, and what was made if something was. A route where it is not has a
//! line in [`NOT_TOLD`], which says why.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode};
use zettel_api::{ApiErrorCode, ChangeKey};
use zettel_ops::Effect;

use super::world::{Credential, all_rows};
use super::{Case, Promise, SUCCEEDS_ELSEWHERE, Sweep};
use crate::support::Answer;

/// What the second request leaves behind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Second {
    Nothing,
    ASession,
    /// When it was.
    ATime,
}

/// Routes that take no notice of a key, or whose caller is unknown by the second time, with the status then.
const NOT_TOLD: [(&str, StatusCode, Second); 8] = [
    // Whoever signs in is known only afterwards. The one before is a session that nobody holds.
    ("POST /api/auth/login", StatusCode::OK, Second::ASession),
    // Signed out is signed out.
    (
        "POST /api/auth/logout",
        StatusCode::NO_CONTENT,
        Second::Nothing,
    ),
    // The link works once.
    (
        "POST /api/auth/password-reset",
        StatusCode::GONE,
        Second::Nothing,
    ),
    // So does this one, and whoever makes an account with it is known only afterwards. Somebody who is signed
    // in is told: see `http_rules/once.rs`.
    (
        "POST /api/auth/invites/accept",
        StatusCode::GONE,
        Second::Nothing,
    ),
    // The question is dropped, and stays so. There is no transaction.
    (
        "DELETE /api/auth/connect",
        StatusCode::NO_CONTENT,
        Second::Nothing,
    ),
    // The first answer brings the session a new secret, so with the old one nobody is signed in.
    (
        "PUT /api/me/password",
        StatusCode::UNAUTHORIZED,
        Second::Nothing,
    ),
    // The case ends the session that it comes from.
    (
        "DELETE /api/me/sessions/{session_id}",
        StatusCode::UNAUTHORIZED,
        Second::Nothing,
    ),
    // Two visits within a minute are one. There is no transaction.
    (
        "PUT /api/workspaces/{workspace_id}/pages/{page_id}/visit",
        StatusCode::NO_CONTENT,
        Second::ATime,
    ),
];

/// Its link takes the place of the one before, and has no id.
const MAKES_NOTHING_WITH_AN_ID: &str = "POST /api/admin/users/{user_id}/reset-link";

pub(super) async fn check(case: &Case, promise: &Promise) -> Result<()> {
    let is_elsewhere = SUCCEEDS_ELSEWHERE.contains(&case.op);
    let is_a_change = promise.operation.is_some() && promise.effect() != Some(Effect::Read);
    if is_elsewhere || !is_a_change || case.op.starts_with(Method::GET.as_str()) {
        return Ok(());
    }
    let sweep = Sweep::new(case, promise).await?;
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
    let before = all_rows(&sweep.db).await?;
    let second = send(sweep, &caller, key).await?;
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
    let new: Vec<_> = after.symmetric_difference(&before).collect();
    ensure!(new.is_empty(), "the second one changed {new:?}");
    let made = second.error()?.made;
    if first.status == StatusCode::CREATED && sweep.case.op != MAKES_NOTHING_WITH_AN_ID {
        let made = made.context("it does not say what was made")?;
        let id = made.id().to_string();
        let is_shown = String::from_utf8_lossy(&first.body).contains(&id);
        ensure!(is_shown, "{made:?} is not in {first:?}");
    }
    Ok(())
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
    assert!(promises.contains_key(MAKES_NOTHING_WITH_AN_ID));
    Ok(())
}
