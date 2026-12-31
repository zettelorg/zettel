//! The options of a select.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{
    ChangeOption, ChangedOption, ListPlace, NewOption, OptionEdit, OptionId, PropertyId,
    PropertyOption, WorkspaceId,
};

use super::{OptionPath, PropertyPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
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
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PropertyPath { property_id }): PathParams<PropertyPath>,
    Body(new): Body<NewOption>,
) -> Result<(StatusCode, Json<PropertyOption>), AppError> {
    let to = ListPlace::read(new.position, new.after_option_id)?.unwrap_or(ListPlace::Last);
    let made = state.db().create_option(&scope, property_id, (&new, to));
    Ok((StatusCode::CREATED, Json(made.await?)))
}

/// Gives an option another name, colour or place, on every page that has it.
///
/// What is left out stays. The answer has `was`: send it as a request to undo the change. It takes what making one takes.
/// `conflict`: the property has another option with this name, whatever its case (`field` is `name`). `bad_request`:
/// `after_option_id` is no option of this property. `value_changed`: it is not what `expected_name` or `expected_color` says.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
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
        ("option_id" = OptionId, Path),
    ),
    request_body = ChangeOption,
    responses(
        (status = 200, description = "The changed option, and what it was", body = ChangedOption),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_option(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(OptionPath {
        property_id,
        option_id,
    }): PathParams<OptionPath>,
    Body(change): Body<ChangeOption>,
) -> Result<Json<ChangedOption>, AppError> {
    let edit = OptionEdit::try_from(change)?;
    let changed = state
        .db()
        .change_option(&scope, (property_id, option_id), &edit);
    Ok(Json(changed.await?))
}

/// Deletes an option and takes it off every page, also off those that the caller cannot see.
///
/// It can be brought back for 30 days, with `restore_option`. For a column of a database it takes full access to the database. An
/// option of a property of the workspace is deleted by an admin. One that is not there stays away. `conflict`: the property is
/// the tags of the workspace, and a tag is deleted with `delete_tag`, for good.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}",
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
        ("option_id" = OptionId, Path),
    ),
    responses(
        (status = 204, description = "The option is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_option(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(OptionPath {
        property_id,
        option_id,
    }): PathParams<OptionPath>,
) -> Result<StatusCode, AppError> {
    state
        .db()
        .delete_option(&scope, (property_id, option_id))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Brings a deleted option back, to every page that had it.
///
/// It comes back as the last one of its property. `get_property` has those that can be brought back. It takes what deleting it
/// takes. A page that has another option of a `select` by now keeps that. `conflict`: the property has another option with this
/// name by now (`field` is `name`), or 500 of them. `not_found`: it was deleted more than 30 days ago, or never.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/properties/{property_id}/options/{option_id}/restore",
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
        ("option_id" = OptionId, Path),
    ),
    responses(
        (status = 200, description = "The option", body = PropertyOption),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn restore_option(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(OptionPath {
        property_id,
        option_id,
    }): PathParams<OptionPath>,
) -> Result<Json<PropertyOption>, AppError> {
    let restored = state.db().restore_option(&scope, (property_id, option_id));
    Ok(Json(restored.await?))
}
