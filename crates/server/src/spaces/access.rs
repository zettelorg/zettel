//! Who can open a space.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{SetGrant, SpaceId, SpaceSharing, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{FullMember, FullMemberWithFull, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::spaces::manage::SpacePath;
use crate::{ApiError, AppState};

/// Tells who has access to a space, and with it to every page in it that has no access list of
/// its own.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}/access",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
    ),
    responses(
        (status = 200, description = "Who has access", body = SpaceSharing),
        Refusals,
    )
)]
pub(crate) async fn get_space_access(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
) -> Result<Json<SpaceSharing>, AppError> {
    Ok(Json(state.db().space_sharing(&scope, space_id).await?))
}

/// Gives someone access to a space, changes their level, or takes it away.
///
/// `last_full_access`: nobody would have full access. `conflict`: a private space cannot be
/// shared. `not_found` also for a person or a group that is not in the workspace.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}/access",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("share")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
    ),
    request_body = SetGrant,
    responses(
        (status = 204, description = "The access is changed"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_space_access(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
    Body(body): Body<SetGrant>,
) -> Result<StatusCode, AppError> {
    state.db().set_space_grant(&scope, space_id, body).await?;
    Ok(StatusCode::NO_CONTENT)
}
