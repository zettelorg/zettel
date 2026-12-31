//! Where something is unread, for somebody who is in several workspaces.

use axum::Json;
use axum::extract::State;
use zettel_api::UnreadWorkspaceList;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::CurrentSession;
use crate::error::Refusals;

/// Lists the workspaces of the caller in which a notification is unread, each with how many.
///
/// It counts as the count of each workspace does: only what is about a page that the caller can open there
/// now. A workspace without anything unread is left out.
#[utoipa::path(
    get,
    path = "/api/me/unread",
    tag = "me",
    extensions(("x-audience" = json!("session")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The workspaces with something unread", body = UnreadWorkspaceList),
        Refusals,
    )
)]
pub(crate) async fn list_unread_workspaces(
    State(state): State<AppState>,
    CurrentSession(session): CurrentSession,
) -> Result<Json<UnreadWorkspaceList>, AppError> {
    Ok(Json(state.db().unread_everywhere(&session).await?.into()))
}
