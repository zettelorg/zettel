//! New rows, and rows that are dragged.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{MoveRow, NewRow, PageId, RowDraft, RowMove, RowPage, WorkspaceId};

use super::{DatabasePath, RowPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// Makes a row of a database, with the values that it has from the start.
///
/// `{"page_id": "…", "title": "Order seeds", "values": {"Status": "Doing", "Due": "2026-05-01"}}`, where `page_id` is the
/// database. Name each column as `get_database` does. The answer has the `id` and the `url` of the row.
///
/// The row is a page below the database, as `create_page` makes one there. `bad_request`: a value does not
/// fit its property, or there is no such row to go before or after. `page_trashed`: the database is in the trash.
/// `not_found`: the page is no database.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/rows",
    tag = "databases",
    extensions(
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
        (status = 201, description = "The new row", body = RowPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_row(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
    Body(new): Body<NewRow>,
) -> Result<(StatusCode, Json<RowPage>), AppError> {
    let draft = RowDraft::read(new, page_id)?;
    let made = state.db().create_row(&scope, page_id, &draft).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Moves a row among the others, and changes the values that put it in another group, as one change.
///
/// `{"page_id": "…", "row_page_id": "…", "values": {"Status": "Doing"}, "after_page_id": "…"}`: `page_id` is the database, and
/// `row_page_id` the row. To undo it, send the `was` of the answer.
///
/// It takes `edit` on the row for its values, and on the database for its place. `bad_request`: a value
/// does not fit its property, or there is no such row to go before or after. `value_changed`: something has another value by now
/// than `expected` says. `not_found`: the page is no row of this database.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/rows/{row_page_id}",
    tag = "databases",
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
        ("row_page_id" = PageId, Path),
    ),
    request_body = MoveRow,
    responses(
        (status = 200, description = "The row in its new place, and what it was", body = RowPage),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn move_row(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(RowPath {
        page_id,
        row_page_id,
    }): PathParams<RowPath>,
    Body(to): Body<MoveRow>,
) -> Result<Json<RowPage>, AppError> {
    let to = RowMove::read(&to, page_id)?;
    let moved = state.db().move_row(&scope, (page_id, row_page_id), &to);
    Ok(Json(moved.await?))
}
