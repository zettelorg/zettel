//! The tags of a workspace.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{ChangeTag, NewTag, SearchText, Tag, TagEdit, TagId, TagList, WorkspaceId};

use super::TagPath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, FullMember, PageScoped, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};
use crate::{ApiError, AppState};

/// `?name=`, a part of the name of what is looked for.
#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    name: Option<SearchText>,
}

/// Lists the tags of the workspace, by name.
///
/// A guest, and a token for one space, get only those that are on a page they can read.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/tags",
    tag = "tags",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("name" = Option<SearchText>, Query, description = "Only the tags that have this in their name, whatever its case and accents"),
    ),
    responses(
        (status = 200, description = "The tags", body = TagList),
        Refusals,
    )
)]
pub(crate) async fn list_tags(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(Named { name }): Query<Named>,
) -> Result<Json<TagList>, AppError> {
    let db = state.db();
    let tags = match name {
        None => db.tags(&scope).await?,
        Some(part) => db.tags_named(&scope, &part).await?,
    };
    Ok(Json(tags.into()))
}

/// Makes a tag that is on no page yet.
///
/// Everybody in the workspace but guests can see its name. `conflict`: there is one with this name, whatever
/// its case (`field` is `name`), or the workspace has 5,000 tags, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/tags",
    tag = "tags",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = NewTag,
    responses(
        (status = 201, description = "The new tag", body = Tag),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_tag(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
    Body(new): Body<NewTag>,
) -> Result<(StatusCode, Json<Tag>), AppError> {
    let tag = state.db().create_tag(&scope, &new).await?;
    Ok((StatusCode::CREATED, Json(tag)))
}

/// Gives a tag another name, another colour, or both, on every page that has it.
///
/// What is left out stays as it is. `conflict`: there is another one with this name, whatever its case (`field` is `name`).
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/tags/{tag_id}",
    tag = "tags",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("tag_id" = TagId, Path),
    ),
    request_body = ChangeTag,
    responses(
        (status = 200, description = "The changed tag", body = Tag),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_tag(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMember>,
    PathParams(TagPath { tag_id }): PathParams<TagPath>,
    Body(edit): Body<ChangeTag>,
) -> Result<Json<Tag>, AppError> {
    let edit = TagEdit::try_from(edit)?;
    Ok(Json(state.db().edit_tag(&scope, tag_id, &edit).await?))
}

/// Deletes a tag and takes it off every page, also off those that the caller cannot see.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/tags/{tag_id}",
    tag = "tags",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("tag_id" = TagId, Path),
    ),
    responses(
        (status = 204, description = "There is no such tag any more"),
        Refusals,
    )
)]
pub(crate) async fn delete_tag(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
    PathParams(TagPath { tag_id }): PathParams<TagPath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_tag(&scope, tag_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
