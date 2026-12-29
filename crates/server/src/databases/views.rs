//! The views of a database.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{NewView, PageId, View, ViewEdit, ViewId, WorkspaceId};

use super::{DatabasePath, ViewPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Makes a view of a database, for everybody who can open it.
///
/// `bad_request`: its setup names a property that the caller does not know, or that is of another kind
/// than a test, a sort or a group needs. `conflict`: the database has 50 views, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/views",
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
    request_body = NewView,
    responses(
        (status = 201, description = "The new view", body = View),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_view(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
    Body(_new): Body<NewView>,
) -> Result<(StatusCode, Json<View>), AppError> {
    Err(not_built())
}

/// Changes the name, the setup or the place of a view, for everybody.
///
/// `bad_request` as for `create_view`. `conflict`: somebody changed the view since `seen`, or the caller
/// was given only a part of its setup, and can save it as a new view.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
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
        ("view_id" = ViewId, Path),
    ),
    request_body = ViewEdit,
    responses(
        (status = 200, description = "The changed view", body = View),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_view(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(ViewPath {
        page_id: _page,
        view_id: _view,
    }): PathParams<ViewPath>,
    Body(_edit): Body<ViewEdit>,
) -> Result<Json<View>, AppError> {
    Err(not_built())
}

/// Deletes a view of a database, for everybody.
///
/// No row is changed. A view that is not there stays away. `conflict`: it is the only view.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("destroy")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("view_id" = ViewId, Path),
    ),
    responses(
        (status = 204, description = "The view is gone"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_view(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberWithFull>,
    PathParams(ViewPath {
        page_id: _page,
        view_id: _view,
    }): PathParams<ViewPath>,
) -> Result<StatusCode, AppError> {
    Err(not_built())
}
