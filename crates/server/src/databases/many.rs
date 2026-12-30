//! Values of many rows, changed together.

use axum::Json;
use axum::extract::State;
use zettel_api::{ChangedRows, PageId, RowsChange, WorkspaceId};

use super::DatabasePath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Changes up to 100 values of rows of one database: all of them, or none.
///
/// It takes `edit` on each row. `bad_request`: a page is no row of this database that the caller can see,
/// or a value does not fit its property. `value_changed`: a text is not the one that was expected.
/// `conflict`: a cell would hold more than 100 things.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/rows",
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
    ),
    request_body = RowsChange,
    responses(
        (status = 200, description = "What the changed cells hold now", body = ChangedRows),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_rows(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Body(_changes): Body<RowsChange>,
) -> Result<Json<ChangedRows>, AppError> {
    Err(not_built())
}
