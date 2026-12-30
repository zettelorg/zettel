//! New rows, and rows that are dragged.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{ChangedRows, NewRow, Page, PageId, RowMove, WorkspaceId};

use super::{DatabasePath, RowPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Makes a row of a database, with the values that it has from the start.
///
/// The row is a page below the database, as `create_page` makes one there. `bad_request`: a value does not
/// fit its property, or the order names no row that the caller can see. `page_trashed`: the database is in
/// the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/rows",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = NewRow,
    responses(
        (status = 201, description = "The page of the new row", body = Page),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_row(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Body(_new): Body<NewRow>,
) -> Result<(StatusCode, Json<Page>), AppError> {
    Err(not_built())
}

/// Moves a row among the others, and changes the values that put it in another group, as one change.
///
/// It takes `edit` on the row for its values, and on the database for the order. `bad_request`: a value
/// does not fit its property, or the order names no row that the caller can see. `value_changed`: a text
/// is not the one that was expected.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("row_page_id" = PageId, Path),
    ),
    request_body = RowMove,
    responses(
        (status = 200, description = "What the changed cells hold now", body = ChangedRows),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn move_row(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(RowPath {
        page_id: _page,
        row_page_id: _row,
    }): PathParams<RowPath>,
    Body(_to): Body<RowMove>,
) -> Result<Json<ChangedRows>, AppError> {
    Err(not_built())
}
