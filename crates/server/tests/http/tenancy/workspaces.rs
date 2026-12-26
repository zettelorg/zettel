//! Workspaces themselves.

use anyhow::Result;
use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use zettel_api::{ApiErrorCode, WorkspaceRole, WorkspaceSummary};

use super::{send, uri, world};

#[tokio::test]
async fn a_workspace_is_made_renamed_and_deleted_by_typing_its_address() -> Result<()> {
    let (db, world, app) = world().await?;
    let root = &world.instance_admin;
    let new = json!({ "name": "Work", "slug": "work" });
    let made = send(&app, root, Method::POST, "/api/workspaces", new.clone()).await?;
    assert_eq!(made.status, StatusCode::CREATED);
    let made: WorkspaceSummary = made.json()?;
    assert_eq!(
        (made.slug.as_str(), made.role),
        ("work", WorkspaceRole::Owner)
    );
    let taken = send(&app, root, Method::POST, "/api/workspaces", new).await?;
    assert_eq!(taken.refused_as()?, (409, ApiErrorCode::SlugTaken));
    assert_eq!(taken.error()?.field.as_deref(), Some("slug"));

    let path = format!("/api/workspaces/{}", made.id.0);
    let name = json!({ "name": "Office" });
    let renamed = send(&app, root, Method::PATCH, &path, name).await?;
    let renamed: WorkspaceSummary = renamed.json()?;
    assert_eq!(
        (renamed.name.as_str(), &renamed.slug),
        ("Office", &made.slug)
    );
    let seen = send(&app, root, Method::GET, &path, Value::Null).await?;
    assert_eq!(seen.json::<WorkspaceSummary>()?, renamed);

    let delete = |query: &str| {
        let uri = format!("{path}{query}");
        let app = app.clone();
        async move { send(&app, root, Method::DELETE, &uri, Value::Null).await }
    };
    for wrong in [
        "",
        "?confirm=",
        "?confirm=office",
        "?confirm=a",
        "?confirm=WORK",
    ] {
        let refused = delete(wrong).await?;
        assert_eq!(
            refused.refused_as()?,
            (400, ApiErrorCode::BadRequest),
            "{wrong}"
        );
    }
    assert_eq!(
        delete("?confirm=work").await?.status,
        StatusCode::NO_CONTENT
    );
    let gone = delete("?confirm=work").await?;
    assert_eq!(gone.refused_as()?, (404, ApiErrorCode::NotFound));
    let other = send(
        &app,
        &world.a.guest,
        Method::GET,
        &uri(&world.a, ""),
        Value::Null,
    )
    .await?;
    let other: WorkspaceSummary = other.json()?;
    assert_eq!((other.id, other.role), (world.a.id, WorkspaceRole::Guest));
    db.close().await
}
