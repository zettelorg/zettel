//! The properties of a workspace, and changes to any property.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{NewProperty, Property, PropertyEdit, PropertyId, PropertyList, WorkspaceId};

use super::PropertyPath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, FullMember, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Lists the properties of the workspace, by name.
///
/// The columns of databases are not among them: `get_database` has those. A guest, and a token for one
/// space, get only those that a page has a value of which they can read.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/properties",
    tag = "properties",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The properties", body = PropertyList),
        Refusals,
    )
)]
pub(crate) async fn list_properties(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
) -> Result<Json<PropertyList>, AppError> {
    Err(not_built())
}

/// Makes a property of the workspace, which any page can have a value of.
///
/// Everybody in the workspace but guests can see its name. `conflict`: there is one with this name,
/// whatever its case and its accents, or the name is "Tags", which the tags of the workspace have (`field`
/// is `name`), or the workspace has 500 properties, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/properties",
    tag = "properties",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewProperty,
    responses(
        (status = 201, description = "The new property", body = Property),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_property(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMember>,
    Body(_new): Body<NewProperty>,
) -> Result<(StatusCode, Json<Property>), AppError> {
    Err(not_built())
}

/// Gives a property another name, or has a relation offer other pages, wherever the property stands.
///
/// For a column of a database it takes `edit` on the database. A property of the workspace is changed by
/// everybody but guests. `conflict`: its home has another one with this name, whatever its case and its
/// accents, or it is of the workspace and the name is "Tags" (`field` is `name`); or it is the tags of the
/// workspace, which cannot be changed. `bad_request`: `set_offers` for a property that is no relation (`field` is `edit`).
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}",
    tag = "properties",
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
        ("property_id" = PropertyId, Path),
    ),
    request_body = PropertyEdit,
    responses(
        (status = 200, description = "The changed property", body = Property),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_property(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PropertyPath {
        property_id: _property,
    }): PathParams<PropertyPath>,
    Body(_edit): Body<PropertyEdit>,
) -> Result<Json<Property>, AppError> {
    Err(not_built())
}

/// Deletes a property and its values on every page, also on those that the caller cannot see.
///
/// It can be brought back for 30 days, and is gone for good then. For a column of
/// a database it takes full access to the database. A property of the workspace is deleted by an admin.
/// One that is not there stays away. `conflict`: it is the tags of the workspace.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}",
    tag = "properties",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("destroy")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("property_id" = PropertyId, Path),
    ),
    responses(
        (status = 204, description = "The property is deleted"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_property(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PropertyPath {
        property_id: _property,
    }): PathParams<PropertyPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}

/// Brings a deleted property back, with the values that the pages had of it.
///
/// It takes what deleting it takes. A column of a database comes back as its last one. `conflict`: its home
/// has another one with this name by now (`field` is `name`), or as many as it can have: 500 properties in
/// a workspace, 100 columns in a database. `not_found`: it was deleted more than 30 days ago, or never.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/restore",
    tag = "properties",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("property_id" = PropertyId, Path),
    ),
    responses(
        (status = 200, description = "The property that is there again", body = Property),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn restore_property(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PropertyPath {
        property_id: _property,
    }): PathParams<PropertyPath>,
) -> Result<Json<Property>, AppError> {
    Err(not_built())
}
