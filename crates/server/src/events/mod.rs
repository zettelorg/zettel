//! What changes in a workspace, as it happens.

use axum::extract::State;
use axum::response::Response;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::WorkspaceId;

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::stub::not_built;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(watch_events))
}

/// Opens a WebSocket on which the server says what changed in the workspace, so far as the caller
/// may know.
///
/// Each text frame is one `WorkspaceEvent`; load data after `ready`. The client sends nothing.
/// The server closes with 4401 when the session or token ended, 4403 when the caller is no longer
/// a member, 4404 when the workspace is deleted, and 1001, 1011 or 1013 when it is worth
/// connecting again.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/events",
    tag = "events",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 101, description = "The socket"),
        Refusals,
    )
)]
pub(crate) async fn watch_events(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
) -> Result<Response, AppError> {
    Err(not_built())
}
