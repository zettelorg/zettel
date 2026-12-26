//! Pages whose content cannot be read any more.

use axum::Json;
use axum::extract::State;
use zettel_api::{LastGoodBody, PageId, RecoverBody, WorkspaceId, WrittenBody};

use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberSession, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Gets the last content of a damaged page that can still be read.
///
/// `conflict`: the page is not damaged. `not_found`: also when nothing readable is left, and the page can
/// only start empty.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/recovery",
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
        (status = 200, description = "What the page can start again with", body = LastGoodBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn get_page_recovery(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
) -> Result<Json<LastGoodBody>, AppError> {
    Err(not_built())
}

/// Starts a damaged page again with the content that was offered, or empty.
///
/// What could not be read is kept in the database. `conflict`: the page is not damaged, or another version
/// is offered by now. `page_trashed`: the page is in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/body/recover",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = RecoverBody,
    responses(
        (status = 200, description = "The version it starts with", body = WrittenBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn recover_page(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberSession>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
    Body(_recover): Body<RecoverBody>,
) -> Result<Json<WrittenBody>, AppError> {
    Err(not_built())
}
