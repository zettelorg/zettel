//! The options of a select.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{NewOption, OptionEdit, OptionId, PropertyId, PropertyOption, WorkspaceId};

use super::{OptionPath, PropertyPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Gives a select one more option.
///
/// For a column of a database it takes `edit` on the database. An option of a property of the workspace
/// is made by everybody but guests. The tags of the workspace are made with `create_tag`. `conflict`: the
/// property has an option with this name, whatever its case (`field` is `name`), or it has 500 options,
/// which is the most, or it is the tags of the workspace. `bad_request`: the property is of a kind that has
/// no options.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/options",
    tag = "properties",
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
        ("property_id" = PropertyId, Path),
    ),
    request_body = NewOption,
    responses(
        (status = 201, description = "The new option", body = PropertyOption),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_option(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PropertyPath {
        property_id: _property,
    }): PathParams<PropertyPath>,
    Body(_new): Body<NewOption>,
) -> Result<(StatusCode, Json<PropertyOption>), AppError> {
    Err(not_built())
}

/// Gives an option another name, colour or place, on every page that has it.
///
/// It takes what making one takes. `conflict`: the property has another option with this name, whatever
/// its case (`field` is `name`). `bad_request`: `after` names no option of this property.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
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
        ("option_id" = OptionId, Path),
    ),
    request_body = OptionEdit,
    responses(
        (status = 200, description = "The changed option", body = PropertyOption),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_option(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(OptionPath {
        property_id: _property,
        option_id: _option,
    }): PathParams<OptionPath>,
    Body(_edit): Body<OptionEdit>,
) -> Result<Json<PropertyOption>, AppError> {
    Err(not_built())
}

/// Deletes an option and takes it off every page, also off those that the caller cannot see.
///
/// For a column of a database it takes full access to the database. An option of a property of the
/// workspace is deleted by an admin. One that is not there stays away. `conflict`: the property is the tags of the workspace, and a tag
/// is deleted with `delete_tag`.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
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
        ("option_id" = OptionId, Path),
    ),
    responses(
        (status = 204, description = "The option is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_option(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberWithFull>,
    PathParams(OptionPath {
        property_id: _property,
        option_id: _option,
    }): PathParams<OptionPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
