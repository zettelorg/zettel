//! Making a database, and reading what it is made of.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use zettel_api::{AccessLevel, Database, DatabaseDraft, NewDatabase, PageId, WorkspaceId};

use super::DatabasePath;
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberWithFull, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// Makes a database in a space or below another page, with its columns.
///
/// `{"title": "Tasks", "parent_page_id": "…", "columns": [{"name": "Status", "kind": "select", "options": ["To do", "Done"]},
/// {"name": "Due", "kind": "date"}]}`. Every row has a title beside these. `create_row` makes rows.
///
/// It is a page, and whatever is made below it or moved there is one of its rows. It has one view, a table of all rows. It
/// takes `edit` on the page or the space it goes in. `page_trashed`: the parent is in the trash. `bad_request`: there is no such
/// page to go before or after. `conflict`: two columns have the same name.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases",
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
    ),
    request_body = NewDatabase,
    responses(
        (status = 201, description = "The new database", body = Database),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn create_database(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Body(new): Body<NewDatabase>,
) -> Result<(StatusCode, Json<Database>), AppError> {
    let draft = DatabaseDraft::try_from(new)?;
    let made = state.db().create_database(&scope, &draft).await?;
    Ok((StatusCode::CREATED, Json(made)))
}

/// Reads the columns and the views of a database.
///
/// `columns` say what a row can have: their `name` and `kind`, and of a select its `options`. Use these in `search_rows`,
/// `create_row` and `change_page_properties`. `views` are the tables, boards and calendars of people.
///
/// Its rows are asked for with `search_rows`. What a view names and the caller cannot see is left
/// out, and the view says `in_part`. `not_found`: the page is no database, or the caller cannot open it.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}",
    tag = "databases",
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
        (status = 200, description = "The database", body = Database),
        Refusals,
    )
)]
pub(crate) async fn get_database(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
) -> Result<Json<Database>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    Ok(Json(state.db().database(&page.await?).await?))
}

/// Turns a page into a database: the pages right below it become its rows.
///
/// Its text stays. There is no way back but moving the rows out. A page that is a database already stays
/// as it is. `page_trashed`: the page is in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/database",
    tag = "databases",
    extensions(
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberWithFull>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<Database>, AppError> {
    let turned = state.db().turn_into_database(&scope, page_id).await?;
    Ok(Json(turned))
}
