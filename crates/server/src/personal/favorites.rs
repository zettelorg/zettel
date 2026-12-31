//! The caller's favourites.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{FavoriteList, PageId, SetFavorite, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberSession, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;

/// Lists the caller's favourites in their order.
///
/// A page that they cannot see any more, or that is in the trash, is left out.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/favorites",
    tag = "favorites",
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
        (status = 200, description = "The favourites", body = FavoriteList),
        Refusals,
    )
)]
pub(crate) async fn list_favorites(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
) -> Result<Json<FavoriteList>, AppError> {
    Ok(Json(state.db().favorites(&scope).await?.into()))
}

/// Makes a page a favourite, or moves it among the caller's favourites.
///
/// `bad_request`: `before` or `after` names no other favourite.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/favorite",
    tag = "favorites",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("view")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = SetFavorite,
    responses(
        (status = 204, description = "The page is a favourite"),
        Refusals,
    )
)]
pub(crate) async fn set_favorite(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(SetFavorite { order }): Body<SetFavorite>,
) -> Result<StatusCode, AppError> {
    state.db().set_favorite(&scope, page_id, order).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Takes a page out of the caller's favourites.
///
/// Also succeeds when it is not in them.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/favorite",
    tag = "favorites",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("view")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 204, description = "The page is no favourite"),
        Refusals,
    )
)]
pub(crate) async fn remove_favorite(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<StatusCode, AppError> {
    state.db().remove_favorite(&scope, page_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
