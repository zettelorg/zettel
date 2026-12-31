//! Reading and writing what is on a page, as programs do, also while people type on it.

mod access;
mod assistant;
mod backlinks;
mod comments;
mod copies;
mod editors;
mod flat;
mod headings;
mod history;
mod markdown;
mod mentions;
mod parts;
mod reading;
mod recovery;
mod support;
mod typing;
mod writing;

use anyhow::Result;
use axum::http::Method;
use serde_json::json;
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{PageWorld, World};

use crate::support::App;

/// Nothing is written by a request that can mean two things, and it is told which field to change.
#[tokio::test]
async fn a_write_that_does_not_say_one_thing_is_refused_by_its_field() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let pages = PageWorld::create(&db, &world.a).await?;
    let app = App::new(&db);
    let (workspace, page) = (world.a.id.0, pages.root.0);
    for (method, route, body, field) in [
        (
            Method::PUT,
            "body",
            json!({ "mode": "replace", "blocks": [], "heading": "Milk" }),
            "heading",
        ),
        (
            Method::PUT,
            "markdown",
            json!({ "markdown": "", "expected": null }),
            "mode",
        ),
        (
            Method::PUT,
            "markdown",
            json!({ "mode": "exchange", "pieces": [] }),
            "pieces",
        ),
        (
            Method::PUT,
            "markdown",
            json!({ "mode": "append", "markdown": "x", "pieces": [{ "old": "a", "new": "b" }] }),
            "pieces",
        ),
        (Method::POST, "body/recover", json!({}), "from"),
    ] {
        let uri = format!("/api/workspaces/{workspace}/pages/{page}/{route}");
        let call = app.call(method, &uri).cookie(&world.a.member);
        let answer = call.json(body.to_string()).send().await?;
        assert_eq!(
            answer.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{body}"
        );
        let error = answer.error()?;
        assert_eq!(error.field.as_deref(), Some(field), "{error:?}");
    }
    db.close().await
}
