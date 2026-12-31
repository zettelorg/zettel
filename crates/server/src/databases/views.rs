//! The views of a database.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{ChangeView, ChangedView, NewView, PageId, View, ViewId, WorkspaceId};

use super::{DatabasePath, ViewPath};
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::{ApiError, AppState};

/// Makes a view of a database, for everybody who can open it.
///
/// `{"page_id": "…", "name": "This week", "layout": "board", "group_by": "Status", "filters": [{"property": "Due", "is": "within",
/// "value": "today/today+7"}], "sorts": [{"property": "Due"}]}`.
///
/// `bad_request`: it names something that the caller does not know, or that is of another kind
/// than a filter, a sort or a group needs. `conflict`: the database has 50 views, which is the most.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/views",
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
    request_body = NewView,
    responses(
        (status = 201, description = "The new view", body = View),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_view(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
    Body(new): Body<NewView>,
) -> Result<(StatusCode, Json<View>), AppError> {
    let to = new.place()?;
    let made = state.db().create_view(&scope, page_id, (&new, to)).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Changes the name, the place or anything else of a view, for everybody.
///
/// What is left out stays, and `filters` are all filters. To undo it, send the `was` of the answer.
///
/// `bad_request` as for `create_view`. `value_changed`: somebody changed the view since the `expected_version`. `conflict`: its filters
/// name something that the caller cannot see, so they cannot replace them, and can save theirs as a new view.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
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
        ("view_id" = ViewId, Path),
    ),
    request_body = ChangeView,
    responses(
        (status = 200, description = "The changed view, and what it was", body = ChangedView),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_view(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(ViewPath { page_id, view_id }): PathParams<ViewPath>,
    Body(change): Body<ChangeView>,
) -> Result<Json<ChangedView>, AppError> {
    let to = change.place()?;
    let changed = state
        .db()
        .change_view(&scope, (page_id, view_id), (&change, to));
    Ok(Json(changed.await?))
}

/// Deletes a view of a database, for everybody.
///
/// No row is changed. A view that is not there stays away. `conflict`: it is the only view.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/views/{view_id}",
    tag = "databases",
    extensions(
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(ViewPath { page_id, view_id }): PathParams<ViewPath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_view(&scope, (page_id, view_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}
