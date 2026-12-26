//! Making, changing and deleting spaces.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{NewSpace, Space, SpaceEdit, SpaceId, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMember, FullMemberWithFull, PageScoped, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

#[derive(Debug, Deserialize)]
pub(crate) struct SpacePath {
    pub(crate) space_id: SpaceId,
}

/// Lists the spaces the caller can open, team spaces first, in their order.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/spaces",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The spaces", body = [Space]),
        Refusals,
    )
)]
pub(crate) async fn list_spaces(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
) -> Result<Json<Vec<Space>>, AppError> {
    Err(not_built())
}

/// Makes a team space, to which the caller has full access.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/spaces",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("share")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewSpace,
    responses(
        (status = 201, description = "The new space", body = Space),
        Refusals,
    )
)]
pub(crate) async fn create_space(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
    Body(_body): Body<NewSpace>,
) -> Result<(StatusCode, Json<Space>), AppError> {
    Err(not_built())
}

/// Renames a space, changes its icon, or moves it among the others.
///
/// `conflict`: a private space keeps its name, and has no place among the others. `bad_request`: `before` or `after` names a space
/// the caller cannot open.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
    ),
    request_body = SpaceEdit,
    responses(
        (status = 200, description = "The changed space", body = Space),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_space(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberWithFull>,
    PathParams(SpacePath {
        space_id: _space_id,
    }): PathParams<SpacePath>,
    Body(_body): Body<SpaceEdit>,
) -> Result<Json<Space>, AppError> {
    Err(not_built())
}

/// Deletes an empty space.
///
/// `conflict`: it is private, or it still has pages. Those in the trash count, also the ones the
/// caller cannot see.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("destroy")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
    ),
    responses(
        (status = 204, description = "The space is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_space(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberWithFull>,
    PathParams(SpacePath {
        space_id: _space_id,
    }): PathParams<SpacePath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
