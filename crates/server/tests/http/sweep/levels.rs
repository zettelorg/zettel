//! `x-level`: what somebody has to be able to do with a page or a space, whatever their role.
//!
//! Takes every grant in workspace A away. Then nothing in it exists for the caller, who gets the answer
//! for an id that does not exist, or an empty list. Then it gives them each level that is too low, on
//! every list, and expects `forbidden`.

use anyhow::{Context as _, Result, ensure};
use axum::http::StatusCode;
use zettel_api::{AccessLevel, ApiErrorCode, PageId};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use super::world::{Credential, World};
use super::{Case, Promise, Sweep};
use crate::support::{Answer, App};

const LEVELS: [AccessLevel; 4] = [
    AccessLevel::View,
    AccessLevel::Comment,
    AccessLevel::Edit,
    AccessLevel::Full,
];

/// Only for a route that is written, and says a level.
pub(super) async fn check(case: &Case, promise: &Promise) -> Result<()> {
    let Some(needed) = promise.level else {
        return Ok(());
    };
    let db = TestDb::new().await?;
    let sweep = Sweep {
        case,
        promise,
        is_built: true,
        world: World::create(&db).await?,
        app: App::new(&db),
        db,
    };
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
            hidden.body == "[]",
            "it lists what is hidden from the caller: {hidden:?}"
        );
        return Ok(());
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
    for level in LEVELS.into_iter().filter(|level| *level < needed) {
        set_level(sweep, caller, Some(level)).await?;
        let who = Credential::cookie(caller);
        let what = format!("with the level {level:?}");
        sweep.refuses(&who, ApiErrorCode::Forbidden, &what).await?;
    }
    Ok(())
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
