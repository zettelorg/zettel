//! The WebSocket of one page.

use axum::extract::State;
use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::response::Response;
use zettel_api::{AccessLevel, PageId, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{PathParams, upgrade_required};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Opens a WebSocket on which the text of a page is read and edited together with others.
///
/// Every frame is binary. The browser joins with the version of its document schema, its client id
/// and what it has already, and then sends the updates of its editor. The server sends every update once
/// it is stored, and what a `PageServerMessage` says. A page in the trash can be read and not
/// edited. The server closes with 4401 when the session or token ended, 4403 when the page cannot be
/// read any more, 4404 when it is gone, 4400 and 4413 for a frame that it does not take, 4409 for a
/// client id that is somebody else's, 4410 when the page cannot be read, 4412 when it has a new document,
/// 4426 for another version of the schema, and 1001, 1012 or 1013 when it is worth connecting again.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/socket",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 101, description = "The socket"),
        Refusals,
        (status = 426, response = ApiError),
    )
)]
pub(crate) async fn open_page_socket(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, AppError> {
    state
        .db()
        .page_access(&scope, page_id, AccessLevel::View)
        .await?;
    let Ok(_upgrade) = upgrade else {
        return Ok(upgrade_required());
    };
    Err(not_built())
}
