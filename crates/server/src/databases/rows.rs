//! Reading the rows of a database.

use axum::Json;
use axum::extract::State;
use zettel_api::{CountRequest, PageId, RowCount, Rows, RowsRequest, WorkspaceId};

use super::DatabasePath;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMemberAsking, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;

/// Lists rows of a database that the caller can open, by a view or a setup of their own, a part at a time.
///
/// A POST, so that no address says what somebody filters by. To go on, send the same again with the place
/// that the answer gave. A row that the caller cannot open is not there, and nothing says so.
/// `bad_request`: a test or a sort names a property that the caller does not know or that is of another
/// kind, or a place is from another list. `not_found`: the page is no database, or there is no such view.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/search",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-effect" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = RowsRequest,
    responses(
        (status = 200, description = "The rows, in the order that was asked for", body = Rows),
        Refusals,
    )
)]
pub(crate) async fn search_rows(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMemberAsking>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Body(_asked): Body<RowsRequest>,
) -> Result<Json<Rows>, AppError> {
    Err(not_built())
}

/// Counts the rows of a view that the caller can open, up to 10,000.
///
/// `bad_request` and `not_found` as for `search_rows`.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/count",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-effect" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = CountRequest,
    responses(
        (status = 200, description = "How many there are", body = RowCount),
        Refusals,
    )
)]
pub(crate) async fn get_row_count(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMemberAsking>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Body(_asked): Body<CountRequest>,
) -> Result<Json<RowCount>, AppError> {
    Err(not_built())
}
