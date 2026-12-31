//! The columns of a database.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{ColumnMove, Database, NewColumn, PageId, Property, PropertyId, WorkspaceId};

use super::{ColumnPath, DatabasePath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Gives a database a column: a new property of its own, or a property of the workspace.
///
/// Everybody who can open the database sees its name. `conflict`: the database has a column with this
/// name, whatever its case and its accents (`field` is `name`), or it has 100 columns, which is the most. `not_found`:
/// there is no such property of the workspace that the caller knows.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/columns",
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
    request_body = NewColumn,
    responses(
        (status = 201, description = "The property that is a column now", body = Property),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn add_column(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Body(_new): Body<NewColumn>,
) -> Result<(StatusCode, Json<Property>), AppError> {
    Err(not_built())
}

/// Moves a column of a database among the others, for everybody.
///
/// `bad_request`: `after` names no column of this database. `page_trashed`: the database is in the trash.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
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
        ("property_id" = PropertyId, Path),
    ),
    request_body = ColumnMove,
    responses(
        (status = 200, description = "The database, with its columns in their new order", body = Database),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn move_column(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(ColumnPath {
        page_id: _page,
        property_id: _property,
    }): PathParams<ColumnPath>,
    Body(_to): Body<ColumnMove>,
) -> Result<Json<Database>, AppError> {
    Err(not_built())
}

/// Takes a property of the workspace out of the columns of a database.
///
/// The pages keep their values of it. A column that is not there stays away. `conflict`: the property
/// belongs to this database, and is deleted with `delete_property`.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/columns/{property_id}",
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
        ("property_id" = PropertyId, Path),
    ),
    responses(
        (status = 200, description = "The database without the column", body = Database),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn remove_column(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(ColumnPath {
        page_id: _page,
        property_id: _property,
    }): PathParams<ColumnPath>,
) -> Result<Json<Database>, AppError> {
    Err(not_built())
}
