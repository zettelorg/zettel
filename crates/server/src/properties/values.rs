//! What a page has of its properties.

use axum::Json;
use axum::extract::State;
use zettel_api::{AccessLevel, ChangeValues, ChangedValues, PageId, PagePropertyList, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// Lists the properties of a page with their values.
///
/// A row of a database has the columns of its database first, in their order and also where it has no
/// value, then whatever else it has a value of. The tags are not among them: `list_tags_on_page` has
/// those. Of a relation, the pages that the caller cannot open are not named, and `has_hidden` says that there are some.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/properties",
    tag = "properties",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The properties of the page", body = PagePropertyList),
        Refusals,
    )
)]
pub(crate) async fn list_page_properties(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<PagePropertyList>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    Ok(Json(state.db().page_properties(&page.await?).await?))
}

/// Changes what a page has of its properties: a status, a date, people and whatever else there is.
///
/// `{"page_id": "…", "values": {"Status": "Doing", "Due": "2026-05-01", "Effort": 3, "Paid": true, "Who": ["me"]}}`. Name each
/// property as `list_page_properties` does, or by its id, and each option by its name. `""` takes a value away. To undo it, send
/// the `was` of the answer.
///
/// All of it is changed, or nothing is. What holds several things can be changed with `add` and `remove` as well, which leaves the
/// others alone. A row of a database can have values of its columns, and any page of the properties of the workspace.
/// `bad_request`: a property, an option, a person or a page that the caller does not know, or a value that does not fit its
/// property. `value_changed`: something has another value by now than `expected` says. `page_trashed`: the page is in the trash.
/// `conflict`: one of them would hold more than 100 things.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/properties",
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
        ("page_id" = PageId, Path),
    ),
    request_body = ChangeValues,
    responses(
        (status = 200, description = "The changed values as they are now, and what they were", body = ChangedValues),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_page_properties(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(change): Body<ChangeValues>,
) -> Result<Json<ChangedValues>, AppError> {
    let edits = change.read()?;
    let changed = state.db().change_page_values(&scope, page_id, &edits);
    Ok(Json(changed.await?))
}
