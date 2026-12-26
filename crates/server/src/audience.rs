//! How many people read something.

use axum::Json;
use axum::extract::State;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{Audience, PageId, SpaceId, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{FullMember, PageScoped};
use crate::error::Refusals;
use crate::http::PathParams;
use crate::pages::PagePath;
use crate::spaces::SpacePath;

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(get_page_audience))
        .routes(routes!(get_space_audience))
}

/// How many people can read a page, and how many of them are guests.
///
/// Whoever writes on it writes for all of them. It names nobody.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/audience",
    tag = "pages",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The numbers", body = Audience),
        Refusals,
    )
)]
pub(crate) async fn get_page_audience(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<FullMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<Audience>, AppError> {
    Ok(Json(state.db().page_audience(&scope, page_id).await?))
}

/// How many people can read a new page at the top of a space, and how many of them are guests.
///
/// It names nobody. A page in the space may have more readers, or fewer.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}/audience",
    tag = "spaces",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
    ),
    responses(
        (status = 200, description = "The numbers", body = Audience),
        Refusals,
    )
)]
pub(crate) async fn get_space_audience(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<FullMember>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
) -> Result<Json<Audience>, AppError> {
    Ok(Json(state.db().space_audience(&scope, space_id).await?))
}
