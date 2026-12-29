//! Making a database, and reading what it is made of.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{Database, NewPage, Page, PageId, WorkspaceId};

use super::DatabasePath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// Makes a database in a space or below another page, with one table and no columns.
///
/// It is a page, and whatever is made below it or moved there is one of its rows. It takes `edit` on the
/// page or the space it goes in. `page_trashed`: the parent is in the trash. `bad_request`: `before` or
/// `after` names no page in that place that the caller can see.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases",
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
    ),
    request_body = NewPage,
    responses(
        (status = 201, description = "The page of the new database", body = Page),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_database(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    Body(_new): Body<NewPage>,
) -> Result<(StatusCode, Json<Page>), AppError> {
    Err(not_built())
}

/// Reads the columns and the views of a database.
///
/// Its rows are asked for with `search_rows`. Columns and options that the caller does not know are left
/// out, and a view that named one says `in_part`. `not_found`: the page is no database, or the caller
/// cannot open it.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}",
    tag = "databases",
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
        (status = 200, description = "The database", body = Database),
        Refusals,
    )
)]
pub(crate) async fn get_database(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id: _page }): PathParams<DatabasePath>,
) -> Result<Json<Database>, AppError> {
    Err(not_built())
}

/// Turns a page into a database: the pages right below it become its rows.
///
/// Its text stays. There is no way back but moving the rows out. A page that is a database already stays
/// as it is. `page_trashed`: the page is in the trash. `too_many_pages`: it has more than 50,000 pages
/// below it.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/database",
    tag = "databases",
    extensions(
        ("x-not-built" = json!(true)),
        ("x-audience" = json!("member")),
        ("x-token" = json!("full")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("full")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    responses(
        (status = 200, description = "The database that the page is now", body = Database),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn change_page_to_database(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PagePath { page_id: _page }): PathParams<PagePath>,
) -> Result<Json<Database>, AppError> {
    Err(not_built())
}
