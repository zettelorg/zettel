//! Health, build information, and what answers when no route does.

use anyhow::Result;
use axum::http::{HeaderValue, StatusCode, header};
use zettel_api::{ApiErrorCode, Info};
use zettel_test_support::TestDb;

use crate::support::App;

#[tokio::test]
async fn health_reports_ok() -> Result<()> {
    let db = TestDb::new().await?;
    let health = App::new(&db).get("/api/health").await?;
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(&health.body[..], br#"{"status":"ok"}"#);
    db.close().await
}

#[tokio::test]
async fn health_reports_degraded_without_a_database() -> Result<()> {
    let health = App::without_database()?.get("/api/health").await?;
    // Still 200: the process is alive, only its dependency is not.
    assert_eq!(health.status, StatusCode::OK);
    assert_eq!(&health.body[..], br#"{"status":"degraded"}"#);
    Ok(())
}

#[tokio::test]
async fn ready_is_503_until_the_database_answers() -> Result<()> {
    let db = TestDb::new().await?;
    let ready = App::new(&db).get("/api/ready").await?;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(&ready.body[..], br#"{"status":"ok"}"#);
    let waiting = App::without_database()?.get("/api/ready").await?;
    assert_eq!(waiting.refused_as()?, (503, ApiErrorCode::Unavailable));
    db.close().await
}

#[tokio::test]
async fn info_reports_name_and_version() -> Result<()> {
    let db = TestDb::new().await?;
    let info: Info = App::new(&db).get("/api/info").await?.json()?;
    assert_eq!(info.name, "zettel");
    assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
    db.close().await
}

#[tokio::test]
async fn unknown_api_route_is_a_typed_json_404_not_the_spa() -> Result<()> {
    let db = TestDb::new().await?;
    let answer = App::new(&db).get("/api/nope").await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::NotFound));
    assert_eq!(
        answer.headers.get(header::CONTENT_TYPE),
        Some(&HeaderValue::from_static("application/json"))
    );
    assert_eq!(
        &answer.body[..],
        br#"{"code":"not_found","message":"no such API route: /api/nope","field":null}"#
    );
    db.close().await
}

/// Answers depend on who asks, and some hold a secret.
#[tokio::test]
async fn nothing_under_api_may_be_stored() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let no_store = HeaderValue::from_static("no-store");
    for uri in [
        "/api/session",
        "/api/health",
        "/api/nope",
        "/api/openapi.json",
        "/api/docs/",
    ] {
        let answer = app.get(uri).await?;
        assert_eq!(
            answer.headers.get(header::CACHE_CONTROL),
            Some(&no_store),
            "{uri}"
        );
    }
    let failed = App::without_database()?.get("/api/session").await?;
    assert_eq!(failed.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(failed.headers.get(header::CACHE_CONTROL), Some(&no_store));
    db.close().await
}

#[cfg(not(feature = "embed-ui"))]
#[tokio::test]
async fn without_embedded_ui_non_api_paths_explain_themselves() -> Result<()> {
    let db = TestDb::new().await?;
    let answer = App::new(&db).get("/settings").await?;
    assert_eq!(answer.status, StatusCode::NOT_FOUND);
    assert!(String::from_utf8_lossy(&answer.body).contains("embed-ui"));
    assert!(!answer.headers.contains_key(header::CACHE_CONTROL));
    db.close().await
}
