//! The public links of a whole workspace, for its admins. At a browser, like everything about public links.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{PartOf, SetPublicLinks, WorkspaceId, WorkspacePublicLinks};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdminSession};
use crate::error::Refusals;
use crate::http::{Body, Query};

/// Lists the public links of the workspace, newest first.
///
/// The page of a link is named only to an admin who can open it.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/public-links",
    tag = "workspaces",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        PartOf<WorkspacePublicLinks>,
    ),
    responses(
        (status = 200, description = "One part of the links", body = WorkspacePublicLinks),
        Refusals,
    )
)]
pub(crate) async fn list_public_links(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    Query(part): Query<PartOf<WorkspacePublicLinks>>,
) -> Result<Json<WorkspacePublicLinks>, AppError> {
    Ok(Json(state.db().public_links(&scope, part).await?))
}

/// Sets whether the workspace has public links at all.
///
/// `off` ends every one that there is, and `on` brings none of them back.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/public-links",
    tag = "workspaces",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = SetPublicLinks,
    responses(
        (status = 204, description = "It is so now"),
        Refusals,
    )
)]
pub(crate) async fn set_public_links(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    Body(SetPublicLinks { public_links }): Body<SetPublicLinks>,
) -> Result<StatusCode, AppError> {
    state.db().set_public_links(&scope, public_links).await?;
    Ok(StatusCode::NO_CONTENT)
}
