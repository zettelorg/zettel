//! The pages that link to a page.

use axum::Json;
use axum::extract::State;
use zettel_api::{AccessLevel, PageId, PageList, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{After, PathParams, Query};
use crate::pages::PagePath;

/// Lists the pages that link to a page, by id and 100 at a time.
///
/// Only those that the caller can see, and none that is in the trash. A new link is there after some
/// seconds.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/backlinks",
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
        ("after" = Option<PageId>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the pages", body = PageList),
        Refusals,
    )
)]
pub(crate) async fn list_page_backlinks(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(After { after }): Query<After>,
) -> Result<Json<PageList>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    Ok(Json(state.db().backlinks(&page.await?, after).await?))
}
