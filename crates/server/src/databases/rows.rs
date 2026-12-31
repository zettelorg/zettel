//! Reading the rows of a database.

use axum::Json;
use axum::extract::State;
use zettel_api::{AccessLevel, PageId, RowList, SearchRows, WorkspaceId};

use super::DatabasePath;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMemberAsking, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams};

/// Finds rows of a database with their values, by filters and in an order, or as a view shows them.
///
/// `{"page_id": "…", "filters": [{"property": "Status", "is": "any_of", "value": ["Doing"]}, {"property": "Due", "is": "before", "value":
/// "today"}], "sorts": [{"property": "Due"}]}`. Without filters it gives every row. `count` says how many there are in all, and
/// `next` goes in `after` for more.
///
/// A POST, so that no address says what somebody filters by. A row that the caller cannot open is not there, and nothing says
/// so. With `group_by`, or by a view that has one, the answer has the first rows of each group, and `groups` how many each has, and
/// the `value` that a row has there. A calendar is in no groups. With `page_ids` it says where these rows stand now. A row changes its place in the list with its values, and the next part goes on after the last row of the one before all the
/// same. `bad_request`: a filter or a sort names something that the caller does not know or does not fit its kind, or `after`
/// is from another list. `not_found`: the page is no database, or there is no such view.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/databases/{page_id}/search",
    tag = "databases",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-effect" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = SearchRows,
    responses(
        (status = 200, description = "The rows, in the order that was asked for", body = RowList),
        Refusals,
    )
)]
pub(crate) async fn search_rows(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMemberAsking>,
    PathParams(DatabasePath { page_id }): PathParams<DatabasePath>,
    Body(asked): Body<SearchRows>,
) -> Result<Json<RowList>, AppError> {
    asked.days()?;
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    Ok(Json(state.db().search_rows(&page.await?, &asked).await?))
}
