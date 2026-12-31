//! The pages the caller opened last.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{PageId, PartOf, RecentPageList, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberSession, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{PathParams, Query};
use crate::pages::PagePath;

/// Lists the pages the caller opened last, newest first.
///
/// A page that they cannot see any more, or that is in the trash, is left out.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/recent",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        PartOf<RecentPageList>,
    ),
    responses(
        (status = 200, description = "One part of the pages", body = RecentPageList),
        Refusals,
    )
)]
pub(crate) async fn list_recent_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(part): Query<PartOf<RecentPageList>>,
) -> Result<Json<RecentPageList>, AppError> {
    Ok(Json(state.db().recent(&scope, part).await?))
}

/// Remembers that the caller opened a page just now.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/visit",
    tag = "pages",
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
        (status = 204, description = "It is remembered"),
        Refusals,
    )
)]
pub(crate) async fn record_page_visit(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<StatusCode, AppError> {
    state.db().record_visit(&scope, page_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
