//! Health, build information, and what answers when no route does.

use anyhow::{Context as _, Result};
use axum::http::{HeaderValue, Method, StatusCode, header};
use zettel_api::{ApiErrorCode, Info, WorkspaceId};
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
    // `mise run` sets no version, and a release sets the one of its tag.
    assert_eq!(
        info.version,
        option_env!("ZETTEL_VERSION").unwrap_or("0.0.0-dev")
    );
    // A tab that stays open goes by this to know that there is another app.
    assert_eq!(info.ui.is_some(), cfg!(feature = "embed-ui"));
    db.close().await
}

#[tokio::test]
async fn unknown_api_route_is_a_typed_json_404_not_the_spa() -> Result<()> {
    let db = TestDb::new().await?;
    let answer = App::new(&db).get("/api/nope").await?;
    assert_eq!(answer.refused_as()?, (404, ApiErrorCode::UnknownRoute));
    assert_eq!(
        answer.headers.get(header::CONTENT_TYPE),
        Some(&HeaderValue::from_static("application/json"))
    );
    assert_eq!(
        &answer.body[..],
        br#"{"code":"unknown_route","message":"no such API route: /api/nope","field":null,"made":null}"#
    );
    db.close().await
}

/// Programs look here for how to sign in, and must not take the page of the UI for an answer.
#[tokio::test]
async fn what_programs_look_up_about_the_server_is_never_the_ui() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    for uri in [
        "/.well-known",
        "/.well-known/",
        "/.well-known/oauth-protected-resource",
        "/.well-known/oauth-authorization-server/api/mcp",
    ] {
        let answer = app.get(uri).await?;
        let refused = answer.refused_as()?;
        assert_eq!(refused, (404, ApiErrorCode::UnknownRoute), "{uri}");
    }
    let ui = app.get("/.well-known-pages").await?;
    assert!(ui.error().is_err(), "{ui:?}");
    db.close().await
}

/// Not the UI, which would answer 200 with a page.
#[tokio::test]
async fn the_root_of_the_api_is_no_route_either() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    for uri in ["/api", "/api/", "/api/?a=b", "/api/session/"] {
        let answer = app.get(uri).await?;
        assert_eq!(
            answer.refused_as()?,
            (404, ApiErrorCode::UnknownRoute),
            "{uri}"
        );
    }
    let ui = app.get("/apiary").await?;
    assert!(ui.error().is_err(), "{ui:?}");
    db.close().await
}

#[tokio::test]
async fn a_wrong_method_is_a_typed_405_that_names_the_right_ones() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let id = WorkspaceId::generate().0;
    for (method, uri, allowed) in [
        (Method::DELETE, "/api/session".to_owned(), "GET,HEAD"),
        (Method::GET, "/api/auth/login".to_owned(), "POST"),
        (
            Method::PUT,
            format!("/api/workspaces/{id}"),
            "GET,HEAD,PATCH,DELETE",
        ),
        (Method::POST, "/api/openapi.json".to_owned(), "GET,HEAD"),
    ] {
        let answer = app.call(method, &uri).send().await?;
        assert_eq!(
            answer.refused_as()?,
            (405, ApiErrorCode::MethodNotAllowed),
            "{uri}"
        );
        let listed = answer.headers.get(header::ALLOW).context("no Allow")?;
        let mut listed: Vec<_> = listed.to_str()?.split(',').collect();
        let mut allowed: Vec<_> = allowed.split(',').collect();
        listed.sort_unstable();
        allowed.sort_unstable();
        assert_eq!(listed, allowed, "{uri}");
    }
    let unknown = app.call(Method::DELETE, "/api/nope").send().await?;
    assert_eq!(unknown.refused_as()?, (404, ApiErrorCode::UnknownRoute));
    db.close().await
}

/// Answers depend on who asks, and some hold a secret.
#[tokio::test]
async fn nothing_under_api_may_be_stored() -> Result<()> {
    let db = TestDb::new().await?;
    let app = App::new(&db);
    let no_store = HeaderValue::from_static("no-store");
    for uri in [
        "/api",
        "/api/",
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
