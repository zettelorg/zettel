//! The trash.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    MovePage, MovedPage, PageId, PageRestore, PublicConsent, TrashCursor, TrashPages, TrashPart,
    WorkspaceId,
};

use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Publishing, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `?after=`, for the next part of the trash.
#[derive(Debug, Deserialize)]
pub(crate) struct After {
    after: Option<TrashCursor>,
}

/// Lists what the caller can see of the trash, newest first and 500 pages at a time.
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
        ("after" = Option<TrashCursor>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the trash", body = TrashPart),
        Refusals,
    )
)]
pub(crate) async fn list_trashed_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(After { after }): Query<After>,
) -> Result<Json<TrashPart>, AppError> {
    Ok(Json(state.db().trash(&scope, after).await?))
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

/// Puts several pages and everything below them in the trash, all of them or none.
///
/// One that is below another one of them goes along with that, and comes back with it. If one of them cannot
/// go, none does, with the answer that `trash_page` gives for that one. `page_trashed`: one is there already.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/trash",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(("workspace_id" = WorkspaceId, Path)),
    request_body = TrashPages,
    responses(
        (status = 204, description = "The pages are in the trash"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn trash_several_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Body(pages): Body<TrashPages>,
) -> Result<StatusCode, AppError> {
    state.db().trash_pages(&scope, &pages).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes a page out of the trash, with the pages that went there together with it.
///
/// It goes back to where it was if nothing else is said. `parent_trashed`: that is not possible, say another place, with
/// `parent_page_id`, `space_id`, `before_page_id` or `after_page_id`. That is by the rules of a move,
/// `access_would_change` included. `would_be_public`: a public link would show it there, and only a person can agree to
/// that. `page_trashed`: that page is in the trash. `conflict`: the page is not in the trash.
/// `too_many_pages`: more pages would go to another space, or get other readers, than one move takes along.
/// `readers` in the answer says who reads the page now and who did before. It is only there if the page takes its access
/// from another place now, and says nothing about pages below that have lists of their own. `was` is where it was, if it
/// goes to another place.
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
        ("public" = Option<PublicConsent>, Query, description = "`accept` if anybody may read it afterwards, because a public link of a page above shows it. Without that it is refused then. It is ignored from a program"),
    ),
    request_body = MovePage,
    responses(
        (status = 200, description = "The restored page", body = MovedPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn restore_page(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Publishing { public }): Query<Publishing>,
    Body(to): Body<MovePage>,
) -> Result<Json<MovedPage>, AppError> {
    let scope = scope.publishing(public);
    let to = PageRestore::try_from(to)?;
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
