//! The routes of whoever makes workspaces, on a server that leaves that to its admins.

use anyhow::{Result, ensure};
use serde_json::json;
use zettel_api::ApiErrorCode;
use zettel_db::WorkspaceMakers;
use zettel_server::Config;
use zettel_test_support::fixtures::Actor;

use super::Sweep;
use super::world::Credential;
use crate::support::App;

/// Guests are told why on every server, and everybody but the admin on one that leaves it to admins.
pub(super) async fn check(sweep: &Sweep<'_>) -> Result<()> {
    let world = &sweep.world;
    refuses(
        sweep,
        &sweep.app,
        &world.a.guest,
        ApiErrorCode::WorkspacesNotForGuests,
    )
    .await?;
    let config = Config {
        new_workspaces: WorkspaceMakers::Admins,
        ..Config::for_tests()
    };
    let app = App::with_config(&sweep.db, config);
    for actor in [&world.outsider, &world.a.guest, &world.a.owner, &world.both] {
        refuses(sweep, &app, actor, ApiErrorCode::WorkspacesByAdmins).await?;
    }
    let nobody = sweep.call_on(&app, &sweep.params(), world)?.send().await?;
    ensure!(
        nobody.refused_as()? == (401, ApiErrorCode::Unauthenticated),
        "{nobody:?}"
    );
    Ok(())
}

/// Also with a body that makes no sense: nothing that they sent is looked at before.
async fn refuses(sweep: &Sweep<'_>, app: &App, actor: &Actor, code: ApiErrorCode) -> Result<()> {
    let who = Credential::cookie(actor);
    let call =
        || Ok::<_, anyhow::Error>(who.add_to(sweep.call_on(app, &sweep.params(), &sweep.world)?));
    let junk = json!({ "junk": 1 }).to_string();
    for answer in [call()?.send().await?, call()?.json(junk).send().await?] {
        let refused = answer.refused_as()?;
        ensure!(refused == (403, code), "{}: {answer:?}", actor.email);
    }
    Ok(())
}
