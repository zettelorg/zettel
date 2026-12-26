//! The content of a page as Markdown.

use axum::Json;
use axum::extract::State;
use zettel_api::{MarkdownBody, PageId, WorkspaceId, WriteMarkdown, WrittenMarkdown};

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Reads the content of a page as Markdown.
///
/// Pages, files and people are links such as `[Plan](zettel:page/<id>)`, with the title that the caller
/// can see. `loses` names what the page has and Markdown cannot say. `page_damaged`: the content cannot be
/// read; the last version that can is at `recovery`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/markdown",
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
        (status = 200, description = "The content", body = MarkdownBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn read_page(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
) -> Result<Json<MarkdownBody>, AppError> {
    Err(not_built())
}

/// Writes Markdown at the end of a page, in place of all that is there, or in place of single pieces.
///
/// It answers once the change is stored. Only blocks that differ are changed, and the rest keeps its
/// colours and comments. People who have the page open see it at once, and what they type meanwhile stays.
/// `body_changed`: the page, or a title in it, is not as in `expected` any more: read it again. `bad_request`
/// also for a piece that does not occur exactly once. `page_trashed`: the page is in the trash.
/// `page_damaged`: its content has to be recovered first. `payload_too_large`: the request has over 8 MiB,
/// or the page would get too large.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/markdown",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = WriteMarkdown,
    responses(
        (status = 200, description = "The version that has the change, and what was lost", body = WrittenMarkdown),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn write_page(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
    Body(_write): Body<WriteMarkdown>,
) -> Result<Json<WrittenMarkdown>, AppError> {
    Err(not_built())
}
