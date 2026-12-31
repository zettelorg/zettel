//! The properties of a workspace, and changes to any property.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    ChangeProperty, ChangedProperty, NewProperty, Property, PropertyDetails, PropertyDraft,
    PropertyId, PropertyList, WorkspaceId,
};

use super::PropertyPath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, FullMember, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// Lists the properties of the workspace, by name.
///
/// The columns of databases are not among them: `get_database` has those. `{"name": "Priority", "kind": "select", "options": […]}`:
/// name a property in `change_page_properties` by its `name` or its `id`.
///
/// A guest, and a token for one space, get only those that a page has a value of which they can read. An admin also gets those
/// that were deleted in the last 30 days, for `restore_property`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/properties",
    tag = "properties",
    extensions(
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
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
) -> Result<Json<PropertyList>, AppError> {
    Ok(Json(state.db().properties(&scope).await?))
}

/// Reads one property, with its options and with those that were deleted.
///
/// `{"property_id": "…"}`. The id is in `get_database` for a column, in `list_page_properties` for a page and in
/// `list_properties` for the workspace.
///
/// Whoever can read a page that has a value of it, or the database that it belongs to, knows it. `deleted_options` are those of
/// the last 30 days, for `restore_option`: only for somebody who can bring them back.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}",
    tag = "properties",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("property_id" = PropertyId, Path),
    ),
    responses(
        (status = 200, description = "The property", body = PropertyDetails),
        Refusals,
    )
)]
pub(crate) async fn get_property(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PropertyPath { property_id }): PathParams<PropertyPath>,
) -> Result<Json<PropertyDetails>, AppError> {
    Ok(Json(state.db().property(&scope, property_id).await?))
}

/// Makes a property of the workspace, which any page can have a value of.
///
/// `{"name": "Priority", "kind": "select", "options": ["High", "Low"]}`. A column of a database alone is made with `add_column`.
///
/// Everybody in the workspace but guests can see its name. `conflict`: there is one with this name,
/// whatever its case and its accents, or the name is "Tags", which the tags of the workspace have (`field`
/// is `name`), or the workspace has 500 properties, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/properties",
    tag = "properties",
    extensions(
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
    Body(new): Body<NewProperty>,
) -> Result<(StatusCode, Json<Property>), AppError> {
    let draft = PropertyDraft::try_from(new)?;
    let made = state.db().create_property(&scope, &draft).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Gives a property another name, or has a relation offer the rows of another database, wherever the property stands.
///
/// What is left out stays. The answer has `was`: send it as a request to undo the change. For a column of a database it takes
/// `edit` on the database. A property of the workspace is changed by everybody but guests. `conflict`: its home has another one
/// with this name, whatever its case and its accents, or a database would have two columns called so, or it is of the workspace
/// and the name is "Tags" (`field` is `name`); or it is the tags of the workspace, which cannot be changed. `value_changed`: it is
/// not what `expected_name` or `expected_relates_to` says. `bad_request`: `relates_to` for a property that is no relation, or that names no database.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}",
    tag = "properties",
    extensions(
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
    request_body = ChangeProperty,
    responses(
        (status = 200, description = "The changed property, and what it was", body = ChangedProperty),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_property(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PropertyPath { property_id }): PathParams<PropertyPath>,
    Body(change): Body<ChangeProperty>,
) -> Result<Json<ChangedProperty>, AppError> {
    change.check()?;
    let changed = state.db().change_property(&scope, property_id, &change);
    Ok(Json(changed.await?))
}

/// Deletes a property and its values on every page, also on those that the caller cannot see.
///
/// It can be brought back for 30 days, and is gone for good then. For a column of
/// a database it takes full access to the database. A property of the workspace is deleted by an admin.
/// `conflict`: it is the tags of the workspace.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}",
    tag = "properties",
    extensions(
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PropertyPath { property_id }): PathParams<PropertyPath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_property(&scope, property_id).await?;
    Ok(StatusCode::NO_CONTENT)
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PropertyPath { property_id }): PathParams<PropertyPath>,
) -> Result<Json<Property>, AppError> {
    let restored = state.db().restore_property(&scope, property_id).await?;
    Ok(Json(restored))
}
