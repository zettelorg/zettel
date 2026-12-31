//! Making, changing and deleting spaces.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{ChangeSpace, NewSpace, Space, SpaceEdit, SpaceId, SpaceList, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMember, FullMemberWithFull, PageScoped, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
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
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The spaces", body = SpaceList),
        Refusals,
    )
)]
pub(crate) async fn list_spaces(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
) -> Result<Json<SpaceList>, AppError> {
    Ok(Json(state.db().spaces(&scope).await?.into()))
}

/// Makes a team space, to which the caller has full access.
///
/// Without `everyone` nobody else can open it until they are let in with `set_space_access`.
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    Body(body): Body<NewSpace>,
) -> Result<(StatusCode, Json<Space>), AppError> {
    let made = state.db().create_space(&scope, &body).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Renames a space, changes its icon and moves it among the others: one of them, or several at once.
///
/// What is left out stays as it is, and if one of them cannot be done, none is. `icon` as `""` takes the icon away. For
/// its place say `position`, or `before_space_id` or `after_space_id` with the other space. `conflict`: a private space
/// keeps its name, and has no place among the others. `bad_request`: `before_space_id` or `after_space_id` is no team
/// space that the caller can open.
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
    request_body = ChangeSpace,
    responses(
        (status = 200, description = "The changed space", body = Space),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_space(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
    Body(body): Body<ChangeSpace>,
) -> Result<Json<Space>, AppError> {
    let edit = SpaceEdit::try_from(body)?;
    let changed = state.db().edit_space(&scope, space_id, &edit).await?;
    Ok(Json(changed))
}

/// Deletes an empty space.
///
/// `conflict`: it is private and its owner is still in the workspace, or it still has pages. Those in
/// the trash count, also the ones the caller cannot see.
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_space(&scope, space_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
