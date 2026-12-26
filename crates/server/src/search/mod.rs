//! Finding pages by what is on them, and the index that does it.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{SearchIndexInfo, SearchRequest, SearchResponse, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMemberAsking, PageScoped, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::Body;
use crate::stub::not_built;
use crate::{ApiError, AppState};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(search_pages))
        .routes(routes!(get_search_state))
        .routes(routes!(rebuild_search))
}

/// Searches the titles and the text of the pages that the caller can see, 20 at a time.
///
/// Without any text, it lists the newest pages that the filters leave. A filter that names something the
/// caller cannot see leaves none. A POST, so that no address says what somebody looks for. To go on, send the
/// same search with the `next` of the answer as its `after`. `bad_request`: there are more than 20 filters.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/search",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-effect" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = SearchRequest,
    responses(
        (status = 200, description = "One part of the results", body = SearchResponse),
        Refusals,
    )
)]
pub(crate) async fn search_pages(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMemberAsking>,
    Body(_search): Body<SearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    Err(not_built())
}

/// Shows the state of the search index of the workspace.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/search/state",
    tag = "search",
    extensions(("x-audience" = json!("workspace_admin")), ("x-token" = json!("admin"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The index", body = SearchIndexInfo),
        Refusals,
    )
)]
pub(crate) async fn get_search_state(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
) -> Result<Json<SearchIndexInfo>, AppError> {
    Err(not_built())
}

/// Makes the search index of the workspace anew, in the background.
///
/// The old one answers until then, unless it is damaged. `conflict`: that is being done already.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/search/rebuild",
    tag = "search",
    extensions(
        ("x-audience" = json!("workspace_admin")),
        ("x-token" = json!("admin")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 202, description = "The index, which is being made", body = SearchIndexInfo),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn rebuild_search(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<WorkspaceAdmin>,
) -> Result<(StatusCode, Json<SearchIndexInfo>), AppError> {
    Err(not_built())
}
