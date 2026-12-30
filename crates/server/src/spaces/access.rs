//! Who can open a space.

use axum::Json;
use axum::extract::State;
use zettel_api::{GrantWish, LevelSet, SetAccess, SpaceId, SpaceSharing, WorkspaceId};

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
/// Who it is about is said with exactly one of `user_id`, `group_id`, `email`, `person` (the whole name of a member) and
/// `everyone` as `true`, and `level` as `none` takes away what they have by themselves: access through a group or
/// `everyone` stays. The answer says what they can do now with all that they have (`level`), and who can do more or less
/// than before (`readers`: the first 25 of them, and how many others), or only that it is done, if the caller cannot open
/// it any more. `last_full_access`: nobody would have
/// full access. `conflict`: a private space cannot be shared, and a guest cannot have full access. `not_found` also for
/// a person or a group that is not in the workspace. `bad_request`: several people have the name, and are listed.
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
    request_body = SetAccess,
    responses(
        (status = 200, description = "What they can do now", body = LevelSet),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn set_space_access(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberWithFull>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
    Body(body): Body<SetAccess>,
) -> Result<Json<LevelSet>, AppError> {
    let wish = GrantWish::try_from(body)?;
    let set = state.db().set_space_grant(&scope, space_id, wish).await?;
    Ok(Json(set))
}
