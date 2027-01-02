//! The public links of a whole workspace, for its admins. At a browser, like everything about public links.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{PartOf, PublicLinkId, SetPublicLinks, WorkspaceId, WorkspacePublicLinks};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{Scoped, WorkspaceAdminSession};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};

/// `{link_id}`, with the workspace left to [`Scoped`].
#[derive(Debug, Deserialize)]
pub(crate) struct OneLink {
    link_id: PublicLinkId,
}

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

/// Ends one public link of the workspace, at once.
///
/// An admin needs no access to its page for that, and hears nothing about the page. It is done as well if there is no such link.
/// The other links of the page go on.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/public-links/{link_id}",
    tag = "workspaces",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("link_id" = PublicLinkId, Path),
    ),
    responses(
        (status = 204, description = "There is no such link"),
        Refusals,
    )
)]
pub(crate) async fn end_public_link(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdminSession>,
    PathParams(OneLink { link_id }): PathParams<OneLink>,
) -> Result<StatusCode, AppError> {
    state.db().end_public_link(&scope, link_id).await?;
    Ok(StatusCode::NO_CONTENT)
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
