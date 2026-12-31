//! Values of many rows, changed together.

use axum::Json;
use axum::extract::State;
use zettel_api::{ChangeRows, ChangedRows, PageId, WorkspaceId};

use super::DatabasePath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// Changes the values of up to 100 rows of one database: all of them, or none.
///
/// `{"page_id": "…", "rows": [{"page_id": "…", "values": {"Status": "Done"}}]}`, where the first `page_id` is the database. To undo
/// it, send each `was` of the answer with the `id` that it is beside as `page_id`.
///
/// It takes `edit` on each row. `not_found`: a page is no row of this database that the caller can see. `bad_request`: a value does
/// not fit its property. `value_changed`: something has another value by now than `expected` says.
/// `conflict`: a cell would hold more than 100 things.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/rows",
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
    ),
    request_body = ChangeRows,
    responses(
        (status = 200, description = "The changed values as they are now, and what they were", body = ChangedRows),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_rows(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
    Body(changes): Body<ChangeRows>,
) -> Result<Json<ChangedRows>, AppError> {
    let rows = changes.read()?;
    Ok(Json(state.db().change_rows(&scope, page_id, &rows).await?))
}
