//! The cross-site rule on every route. The sweep checks it once more with a valid caller, on the
//! routes that need one.

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use serde_json::Value;
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use crate::support::{App, SEC_FETCH_SITE};

/// The routes that no browser calls.
const CALLED_BY_SERVERS: [&str; 1] = ["/api/auth/sso/{provider}/logout"];

/// Every operation that is not a GET, with something in the place of each parameter.
fn changing_operations() -> Result<Vec<(Method, String)>> {
    let document: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let mut operations = Vec::new();
    for (path, item) in document["paths"].as_object().context("no paths")? {
        if CALLED_BY_SERVERS.contains(&path.as_str()) {
            continue;
        }
        for method in item.as_object().context("not an object")?.keys() {
            let method: Method = method.to_uppercase().parse()?;
            if method != Method::GET {
                operations.push((method, path.replace(['{', '}'], "")));
            }
        }
    }
    Ok(operations)
}

#[tokio::test]
async fn no_route_changes_anything_for_another_site() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let operations = changing_operations()?;
    assert!(operations.len() > 20, "{operations:?}");
    for (method, uri) in operations {
        let silent = app.call_from_anywhere(method.clone(), &uri);
        let foreign = app.call_from_anywhere(method.clone(), &uri);
        for call in [silent, foreign.header(SEC_FETCH_SITE, "cross-site")] {
            let answer = call.json("not json").send().await?;
            assert_eq!(
                answer.refused_as()?,
                (403, ApiErrorCode::CrossOrigin),
                "{method} {uri}"
            );
        }
        let own = app.call(method.clone(), &uri).json("not json");
        let answer = own.send().await?;
        let refused = answer.refused_as().ok();
        assert_ne!(
            refused,
            Some((403, ApiErrorCode::CrossOrigin)),
            "{method} {uri}"
        );
    }
    db.close().await
}

/// Older browsers send only `Origin`.
#[tokio::test]
async fn the_public_url_is_the_origin_that_counts() -> Result<()> {
    let db = TestDb::new().await?;
    let world = World::create(&db).await?;
    let app = App::new(&db);
    for (origin, status) in [
        ("http://localhost:8080", 400),
        ("http://localhost:5173", 403),
    ] {
        let call = app.call_from_anywhere(Method::PATCH, "/api/me");
        let call = call.cookie(&world.both).header(header::ORIGIN, origin);
        let answer = call.json("not json").send().await?;
        assert_eq!(answer.status.as_u16(), status, "{origin}: {answer:?}");
    }
    db.close().await
}
