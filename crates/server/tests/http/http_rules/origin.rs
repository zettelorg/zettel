//! The cross-site rule on every route. The sweep checks it once more with a valid caller, on the
//! routes that need one.

use anyhow::{Context as _, Result};
use axum::http::{Method, header};
use serde_json::Value;
use zettel_api::ApiErrorCode;
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::World;

use crate::support::{App, SEC_FETCH_SITE};

/// Every operation that is not a GET, with something in the place of each parameter. Either those
/// that browsers call, or those that only a provider's server does.
fn changing_operations(by_provider: bool) -> Result<Vec<(Method, String)>> {
    let document: Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let mut operations = Vec::new();
    for (path, item) in document["paths"].as_object().context("no paths")? {
        for (method, operation) in item.as_object().context("not an object")? {
            let method: Method = method.to_uppercase().parse()?;
            let is_providers = operation["x-audience"] == "provider";
            if method != Method::GET && is_providers == by_provider {
                operations.push((method, path.replace(['{', '}'], "")));
            }
        }
    }
    Ok(operations)
}

/// It sends neither header, and no cookie.
#[tokio::test]
async fn a_provider_can_call_its_own_routes() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let operations = changing_operations(true)?;
    assert_eq!(operations.len(), 1, "{operations:?}");
    for (method, uri) in operations {
        let answer = app.call_from_anywhere(method, &uri).send().await?;
        assert_ne!(answer.error()?.code, ApiErrorCode::CrossOrigin, "{uri}");
    }
    db.close().await
}

#[tokio::test]
async fn no_route_changes_anything_for_another_site() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let operations = changing_operations(false)?;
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
