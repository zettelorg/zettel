//! Workspaces, members, groups, invites, API tokens and the audit log. What each may do is tested with
//! the database, in `crates/db/tests/db/tenancy`; here is what a client sees of it.

mod invites;
mod new_workspaces;
mod people;
mod tokens;
mod workspaces;

use anyhow::Result;
use axum::http::{Method, header};
use serde_json::Value;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, Fixture, World};

use crate::support::{Answer, App};

pub(crate) async fn world() -> Result<(TestDb, World, App)> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    Ok((db, world, app))
}

pub(crate) fn uri(workspace: &Fixture, rest: &str) -> String {
    format!("/api/workspaces/{}{rest}", workspace.id.0)
}

/// A request by somebody at a browser. `null` sends no body.
pub(crate) async fn send(
    app: &App,
    actor: &Actor,
    method: Method,
    uri: &str,
    body: Value,
) -> Result<Answer> {
    let call = app.call(method, uri).cookie(actor);
    let call = if body.is_null() {
        call
    } else {
        call.json(body.to_string())
    };
    call.send().await
}

/// The same by a program.
pub(crate) async fn send_with_token(
    app: &App,
    secret: &str,
    method: Method,
    uri: &str,
    body: Value,
) -> Result<Answer> {
    let call = app.call(method, uri);
    let call = call.header(header::AUTHORIZATION, format!("Bearer {secret}"));
    call.json(body.to_string()).send().await
}
