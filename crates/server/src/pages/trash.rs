//! The trash.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{Page, PageId, RestorePage, TrashedPage, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// Lists what the caller can see of the trash, newest first, at most 500 pages.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/trash",
    tag = "pages",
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
        (status = 200, description = "The pages in the trash", body = [TrashedPage]),
        Refusals,
    )
)]
pub(crate) async fn list_trashed_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
) -> Result<Json<Vec<TrashedPage>>, AppError> {
    Ok(Json(state.db().trash(&scope).await?))
}

/// Puts a page and everything below it in the trash.
///
/// `page_trashed`: it is there already.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/trash",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 204, description = "The page is in the trash"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn trash_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<StatusCode, AppError> {
    state.db().trash_page(&scope, page_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes a page out of the trash, with the pages that went there together with it.
///
/// `original`: back to where it was. `parent_trashed`: that is not possible, choose a place.
/// `into`: to the end of another page or space, by the rules of a move, `access_would_change`
/// included. `page_trashed`: that page is in the trash. `conflict`: the page is not in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/restore",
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
    request_body = RestorePage,
    responses(
        (status = 200, description = "The restored page", body = Page),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn restore_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(to): Body<RestorePage>,
) -> Result<Json<Page>, AppError> {
    Ok(Json(state.db().restore_page(&scope, page_id, &to).await?))
}

/// Deletes a page in the trash for good, with the pages below it.
///
/// Pages below it to which the caller lacks full access are kept, in the trash and at the top of
/// their space. `conflict`: the page is not in the trash.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("destroy")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 204, description = "The page is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_page(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_page(&scope, page_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
