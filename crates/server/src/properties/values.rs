//! What a page has of its properties.

use axum::Json;
use axum::extract::State;
use zettel_api::{PageId, PagePropertyList, PropertyId, ValueEdit, ValueNow, WorkspaceId};

use super::ValuePath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Lists the properties of a page with their values.
///
/// A row of a database has the columns of its database first, in their order and also where it has no
/// value, then whatever else it has a value of. The tags are not among them: `list_tags_on_page` has
/// those. Of a relation, the pages that the caller cannot open are not named.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/properties",
    tag = "properties",
    extensions(
        ("x-not-built" = json!(true)),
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
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page }): PathParams<PagePath>,
) -> Result<Json<PagePropertyList>, AppError> {
    Err(not_built())
}

/// Changes what a page has of one property.
///
/// The same change twice is the same as once. `bad_request`: the change does not fit the kind of the
/// property, or names an option, a person or a page that the caller does not know. `value_changed`: the
/// cell holds another text by now than the one that was expected. `page_trashed`: the page is in the
/// trash. `conflict`: the cell would hold more than 100 things.
#[utoipa::path(
    patch,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/properties/{property_id}",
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
        ("page_id" = PageId, Path),
        ("property_id" = PropertyId, Path),
    ),
    request_body = ValueEdit,
    responses(
        (status = 200, description = "What the cell holds now", body = ValueNow),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_page_property(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(ValuePath {
        page_id: _page,
        property_id: _property,
    }): PathParams<ValuePath>,
    Body(_edit): Body<ValueEdit>,
) -> Result<Json<ValueNow>, AppError> {
    Err(not_built())
}
