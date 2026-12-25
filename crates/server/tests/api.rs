//! In-process tests against the real router (`tower::ServiceExt::oneshot`, no
//! socket), each with its own Postgres database cloned from the migrated
//! template (`zettel_test_support::TestDb`).
//!
//! Tests return `anyhow::Result` and use `?`: clippy's test allowances cover
//! `#[test]` bodies, not shared helpers, so helpers propagate errors instead.
//! Every test ends with `db.close().await?`, which drops its database.

use anyhow::Result;
use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::{HeaderValue, Request, StatusCode, header};
use tower::ServiceExt as _;
use zettel_api::{Health, HealthStatus, Info, Item};
use zettel_db::Db;
use zettel_server::AppState;
use zettel_test_support::{TestDb, unreachable_pool};

/// The router, backed by `db`.
fn app(db: &TestDb) -> Router {
    zettel_server::router(AppState::new(Db::from_pool(db.pool().clone())))
}

/// Sends `request` through `app` and returns the status and body.
async fn send(app: &Router, request: Request<Body>) -> Result<(StatusCode, Bytes)> {
    let response = app.clone().oneshot(request).await?;
    let status = response.status();
    Ok((status, to_bytes(response.into_body(), usize::MAX).await?))
}

/// Decodes a typed error body and checks its code.
fn assert_error(body: &Bytes, code: zettel_api::ApiErrorCode) -> Result<zettel_api::ApiErrorBody> {
    let error: zettel_api::ApiErrorBody = serde_json::from_slice(body)?;
    assert_eq!(error.code, code, "unexpected error body: {error:?}");
    Ok(error)
}

async fn get(app: &Router, uri: &str) -> Result<(StatusCode, Bytes)> {
    send(app, Request::get(uri).body(Body::empty())?).await
}

async fn post_json(app: &Router, uri: &str, json: &str) -> Result<(StatusCode, Bytes)> {
    let request = Request::post(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(json.to_owned()))?;
    send(app, request).await
}

/// A router whose database never answers.
fn app_without_database() -> Result<Router> {
    let db = Db::from_pool(unreachable_pool()?);
    Ok(zettel_server::router(AppState::new(db)))
}

#[tokio::test]
async fn health_reports_ok() -> Result<()> {
    let db = TestDb::new().await?;
    let (status, body) = get(&app(&db), "/api/health").await?;
    assert_eq!(status, StatusCode::OK);
    let health: Health = serde_json::from_slice(&body)?;
    assert_eq!(health.status, HealthStatus::Ok);
    assert_eq!(&body[..], br#"{"status":"ok"}"#);
    db.close().await
}

#[tokio::test]
async fn health_reports_degraded_without_a_database() -> Result<()> {
    let (status, body) = get(&app_without_database()?, "/api/health").await?;
    // Still 200: the process is alive, only its dependency is not.
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&body[..], br#"{"status":"degraded"}"#);
    Ok(())
}

#[tokio::test]
async fn items_are_503_without_a_database() -> Result<()> {
    let app = app_without_database()?;
    let (status, body) = get(&app, "/api/items").await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_error(&body, zettel_api::ApiErrorCode::Unavailable)?;
    let (status, body) = post_json(&app, "/api/items", r#"{"name":"x"}"#).await?;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert_error(&body, zettel_api::ApiErrorCode::Unavailable)?;
    Ok(())
}

#[tokio::test]
async fn info_reports_name_and_version() -> Result<()> {
    let db = TestDb::new().await?;
    let (status, body) = get(&app(&db), "/api/info").await?;
    assert_eq!(status, StatusCode::OK);
    let info: Info = serde_json::from_slice(&body)?;
    assert_eq!(info.name, "zettel");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    db.close().await
}

#[tokio::test]
async fn created_items_are_listed_in_order() -> Result<()> {
    let db = TestDb::new().await?;
    let app = app(&db);

    let (status, body) = get(&app, "/api/items").await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(&body[..], b"[]", "a fresh clone has no rows");

    let (status, body) = post_json(&app, "/api/items", r#"{"name":"  first  "}"#).await?;
    assert_eq!(status, StatusCode::CREATED);
    let first: Item = serde_json::from_slice(&body)?;
    assert_eq!(first.name.as_str(), "first", "the name is trimmed");

    let (status, body) = post_json(&app, "/api/items", r#"{"name":"second"}"#).await?;
    assert_eq!(status, StatusCode::CREATED);
    let second: Item = serde_json::from_slice(&body)?;
    assert_ne!(first.id, second.id);

    let (status, body) = get(&app, "/api/items").await?;
    assert_eq!(status, StatusCode::OK);
    let listed: Vec<Item> = serde_json::from_slice(&body)?;
    assert_eq!(listed, vec![first, second]);
    db.close().await
}

/// The response is encoded after the handler has run, so an encoding the
/// server cannot offer must not turn a stored item into an error.
#[tokio::test]
async fn a_write_succeeds_when_the_client_refuses_every_encoding() -> Result<()> {
    let db = TestDb::new().await?;
    let app = app(&db);
    for (refusal, name) in [("*;q=0", "one"), ("identity;q=0", "two")] {
        let request = Request::post("/api/items")
            .header(header::CONTENT_TYPE, "application/json")
            .header(header::ACCEPT_ENCODING, refusal)
            .body(Body::from(format!(r#"{{"name":"{name}"}}"#)))?;
        let (status, body) = send(&app, request).await?;
        assert_eq!(status, StatusCode::CREATED, "{refusal}");
        let created: Item = serde_json::from_slice(&body)?;
        assert_eq!(created.name.as_str(), name);
    }
    let (_, body) = get(&app, "/api/items").await?;
    assert_eq!(serde_json::from_slice::<Vec<Item>>(&body)?.len(), 2);
    db.close().await
}

#[tokio::test]
async fn invalid_item_bodies_are_400() -> Result<()> {
    let db = TestDb::new().await?;
    let app = app(&db);

    let (status, body) = post_json(&app, "/api/items", r#"{"name":"   "}"#).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    let error = assert_error(&body, zettel_api::ApiErrorCode::BadRequest)?;
    assert!(
        error.message.contains("must not be empty"),
        "{}",
        error.message
    );

    let too_long = format!(r#"{{"name":"{}"}}"#, "x".repeat(201));
    let (status, _) = post_json(&app, "/api/items", &too_long).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (status, body) = post_json(&app, "/api/items", "not json").await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert_error(&body, zettel_api::ApiErrorCode::BadRequest)?;

    let (status, _) = post_json(&app, "/api/items", r#"{"title":"x"}"#).await?;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    let (_, body) = get(&app, "/api/items").await?;
    assert_eq!(&body[..], b"[]", "nothing was stored");
    db.close().await
}

#[tokio::test]
async fn test_databases_are_isolated() -> Result<()> {
    let (a, b) = (TestDb::new().await?, TestDb::new().await?);
    assert_ne!(a.name(), b.name());

    let (status, _) = post_json(&app(&a), "/api/items", r#"{"name":"only in a"}"#).await?;
    assert_eq!(status, StatusCode::CREATED);

    let (_, body) = get(&app(&b), "/api/items").await?;
    assert_eq!(&body[..], b"[]", "b must not see a's row");
    let (_, body) = get(&app(&a), "/api/items").await?;
    assert_eq!(serde_json::from_slice::<Vec<Item>>(&body)?.len(), 1);

    a.close().await?;
    b.close().await
}

#[tokio::test]
async fn openapi_document_is_served_and_matches_codegen() -> Result<()> {
    let db = TestDb::new().await?;
    let (status, body) = get(&app(&db), "/api/openapi.json").await?;
    assert_eq!(status, StatusCode::OK);
    let served: serde_json::Value = serde_json::from_slice(&body)?;
    let generated: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    assert_eq!(served, generated);
    assert!(served["paths"]["/api/health"].is_object());
    assert!(served["paths"]["/api/info"].is_object());
    assert!(served["paths"]["/api/items"]["get"].is_object());
    assert!(served["paths"]["/api/items"]["post"].is_object());
    db.close().await
}

#[tokio::test]
async fn swagger_ui_is_served() -> Result<()> {
    let db = TestDb::new().await?;
    let (status, _) = get(&app(&db), "/api/docs/").await?;
    assert_eq!(status, StatusCode::OK);
    db.close().await
}

#[tokio::test]
async fn unknown_api_route_is_a_typed_json_404_not_the_spa() -> Result<()> {
    let db = TestDb::new().await?;
    let request = Request::get("/api/nope").body(Body::empty())?;
    let response = app(&db).oneshot(request).await?;
    assert_eq!(response.status(), StatusCode::NOT_FOUND);
    assert_eq!(
        response.headers().get(header::CONTENT_TYPE),
        Some(&HeaderValue::from_static("application/json"))
    );
    let body = to_bytes(response.into_body(), usize::MAX).await?;
    let error: zettel_api::ApiErrorBody = serde_json::from_slice(&body)?;
    assert_eq!(error.code, zettel_api::ApiErrorCode::NotFound);
    assert_eq!(error.message, "no such API route: /api/nope");
    assert_eq!(
        &body[..],
        br#"{"code":"not_found","message":"no such API route: /api/nope"}"#
    );
    db.close().await
}

#[test]
fn every_error_code_round_trips_through_its_status() {
    use zettel_api::ApiErrorCode;
    use zettel_server::ApiError;

    for (code, status, wire) in [
        (ApiErrorCode::BadRequest, 400, "bad_request"),
        (ApiErrorCode::Unauthenticated, 401, "unauthenticated"),
        (ApiErrorCode::InvalidCredentials, 401, "invalid_credentials"),
        (ApiErrorCode::Forbidden, 403, "forbidden"),
        (ApiErrorCode::CrossOrigin, 403, "cross_origin"),
        (ApiErrorCode::NotFound, 404, "not_found"),
        (ApiErrorCode::Conflict, 409, "conflict"),
        (ApiErrorCode::EmailTaken, 409, "email_taken"),
        (ApiErrorCode::SlugTaken, 409, "slug_taken"),
        (ApiErrorCode::LastOwner, 409, "last_owner"),
        (ApiErrorCode::LastAdmin, 409, "last_admin"),
        (ApiErrorCode::LastFullAccess, 409, "last_full_access"),
        (
            ApiErrorCode::InheritedAccessIsWider,
            409,
            "inherited_access_is_wider",
        ),
        (ApiErrorCode::AccessWouldChange, 409, "access_would_change"),
        (ApiErrorCode::PageTrashed, 409, "page_trashed"),
        (ApiErrorCode::ParentTrashed, 409, "parent_trashed"),
        (ApiErrorCode::LinkInvalid, 410, "link_invalid"),
        (ApiErrorCode::PayloadTooLarge, 413, "payload_too_large"),
        (ApiErrorCode::RateLimited, 429, "rate_limited"),
        (ApiErrorCode::Internal, 500, "internal"),
        (ApiErrorCode::Unavailable, 503, "unavailable"),
    ] {
        let error = ApiError::new(code, "x");
        assert_eq!(error.code(), code);
        assert_eq!(error.status().as_u16(), status, "{wire}");
        assert_eq!(
            serde_json::to_value(code).ok(),
            Some(serde_json::Value::from(wire))
        );
    }
    assert_eq!(ApiError::bad_request("x").code(), ApiErrorCode::BadRequest);
    assert_eq!(ApiError::not_found("x").code(), ApiErrorCode::NotFound);
    assert_eq!(ApiError::internal().code(), ApiErrorCode::Internal);
}

#[test]
fn openapi_documents_the_error_body_and_response() -> Result<()> {
    let doc: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let components = &doc["components"];
    assert!(components["schemas"]["ApiErrorBody"].is_object());
    assert_eq!(
        components["schemas"]["ApiErrorCode"]["enum"]
            .as_array()
            .map(Vec::len),
        Some(21)
    );
    assert_eq!(
        components["responses"]["ApiError"]["content"]["application/json"]["schema"]["$ref"],
        "#/components/schemas/ApiErrorBody"
    );
    Ok(())
}

/// `(status = 4xx, response = ApiError)` on every route, so clients can rely
/// on one error shape and no route repeats it.
#[test]
fn every_documented_failure_is_the_shared_error_response() -> Result<()> {
    let doc: serde_json::Value = serde_json::from_str(&zettel_server::openapi_json()?)?;
    let operations = doc["paths"]
        .as_object()
        .into_iter()
        .flatten()
        .flat_map(|(path, item)| {
            item.as_object()
                .into_iter()
                .flatten()
                .map(move |op| (path, op))
        });
    let mut failures = 0;
    for (path, (method, operation)) in operations {
        for (status, response) in operation["responses"].as_object().into_iter().flatten() {
            if status.starts_with('2') {
                continue;
            }
            failures += 1;
            assert_eq!(
                response["$ref"], "#/components/responses/ApiError",
                "{method} {path} {status}"
            );
        }
    }
    assert!(failures > 0, "no documented failure was checked");
    Ok(())
}

#[cfg(not(feature = "embed-ui"))]
#[tokio::test]
async fn without_embedded_ui_non_api_paths_explain_themselves() -> Result<()> {
    let db = TestDb::new().await?;
    let (status, body) = get(&app(&db), "/settings").await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(String::from_utf8_lossy(&body).contains("embed-ui"));
    db.close().await
}
