//! The routes of whoever makes workspaces, on a server that leaves that to its admins.

use anyhow::{Result, ensure};
use serde_json::json;
use zettel_api::ApiErrorCode;
use zettel_db::WorkspaceMakers;
use zettel_server::Config;

use super::Sweep;
use super::world::Credential;
use crate::support::App;

/// Everybody but the admin is told why, whatever they are in a workspace, and before anything that they sent is
/// looked at.
pub(super) async fn check(sweep: &Sweep<'_>) -> Result<()> {
    let config = Config {
        new_workspaces: WorkspaceMakers::Admins,
        ..Config::for_tests()
    };
    let app = App::with_config(&sweep.db, config);
    let world = &sweep.world;
    let refused = (403, ApiErrorCode::WorkspacesByAdmins);
    for actor in [&world.outsider, &world.a.guest, &world.a.owner, &world.both] {
        let who = Credential::cookie(actor);
        let answer = who.add_to(sweep.call_on(&app, &sweep.params(), world)?);
        let answer = answer.send().await?;
        ensure!(
            answer.refused_as()? == refused,
            "{}: {answer:?}",
            actor.email
        );
        let junk = who.add_to(sweep.call_on(&app, &sweep.params(), world)?);
        let answer = junk.json(json!({ "junk": 1 }).to_string()).send().await?;
        ensure!(
            answer.refused_as()? == refused,
            "{}: {answer:?}",
            actor.email
        );
    }
    let nobody = sweep.call_on(&app, &sweep.params(), world)?.send().await?;
    ensure!(
        nobody.refused_as()? == (401, ApiErrorCode::Unauthenticated),
        "{nobody:?}"
    );
    Ok(())
}
