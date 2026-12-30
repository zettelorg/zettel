//! The rows of a view as a file for a spreadsheet.

use axum::extract::State;
use axum::response::Response;
use serde::Deserialize;
use zettel_api::{PageId, ViewId, WorkspaceId};

use super::DatabasePath;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{PathParams, Query};
use crate::stub::not_built;

/// `?view=`.
#[derive(Debug, Deserialize)]
pub(crate) struct OfView {
    view: ViewId,
}

/// Downloads the rows of a view that the caller can open as CSV, with the names of options, people and
/// pages.
///
/// The first line has the names of the columns that the view shows. `not_found`: the page is no database,
/// or there is no such view.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/csv",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("view" = ViewId, Query, description = "The view whose filter, order and columns the file has"),
    ),
    responses(
        (status = 200, description = "The rows", content(("text/csv"))),
        Refusals,
    )
)]
pub(crate) async fn download_rows(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Query(OfView { view: _view }): Query<OfView>,
) -> Result<Response, AppError> {
    Err(not_built())
}
