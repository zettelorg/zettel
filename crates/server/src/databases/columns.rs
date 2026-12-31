//! The columns of a database.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    ColumnAndPlace, Database, ListPlace, MoveColumn, MovedColumn, NewColumn, PageId, Property,
    PropertyId, WorkspaceId,
};

use super::{ColumnPath, DatabasePath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// Gives a database a column: a new property of its own, or a property of the workspace.
///
/// `{"page_id": "…", "name": "Status", "kind": "select", "options": ["To do", "Done"]}`, or `{"page_id": "…", "property": "Tags"}`.
///
/// Everybody who can open the database sees its name. A view that names its columns shows this one when somebody adds it there.
/// `conflict`: the database has a column with this
/// name, whatever its case and its accents, or it has 100 columns, which is the most. `bad_request`:
/// there is no such property of the workspace that the caller knows. `not_found`: the page is no database.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/columns",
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
    request_body = NewColumn,
    responses(
        (status = 201, description = "The property that is a column now", body = Property),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn add_column(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
    Body(new): Body<NewColumn>,
) -> Result<(StatusCode, Json<Property>), AppError> {
    let column = ColumnAndPlace::try_from(new)?;
    let made = state.db().add_column(&scope, page_id, &column).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Moves a column of a database among the others, for everybody.
///
/// A view that says an order of its own with `column_order` keeps it. The answer has `was`, the place where the column stood:
/// send it as a request to undo the change. `bad_request`: `after_property_id` is no column of this database. `page_trashed`: the database is in the trash.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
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
        ("property_id" = PropertyId, Path),
    ),
    request_body = MoveColumn,
    responses(
        (status = 200, description = "The database, with its columns in their new order, and where the column stood", body = MovedColumn),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn move_column(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(ColumnPath {
        page_id,
        property_id,
    }): PathParams<ColumnPath>,
    Body(to): Body<MoveColumn>,
) -> Result<Json<MovedColumn>, AppError> {
    let to = ListPlace::try_from(to)?;
    let moved = state.db().move_column(&scope, (page_id, property_id), to);
    Ok(Json(moved.await?))
}

/// Takes a property of the workspace out of the columns of a database.
///
/// The pages keep their values of it. `conflict`: the property
/// belongs to this database, and is deleted with `delete_property`.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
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
        ("property_id" = PropertyId, Path),
    ),
    responses(
        (status = 200, description = "The database without the column", body = Database),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn remove_column(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(ColumnPath {
        page_id,
        property_id,
    }): PathParams<ColumnPath>,
) -> Result<Json<Database>, AppError> {
    let left = state.db().remove_column(&scope, (page_id, property_id));
    Ok(Json(left.await?))
}
