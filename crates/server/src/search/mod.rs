//! Finding pages by what is on them, and the index that does it.

mod again;
mod backlog;
mod copy;
mod desk;
mod flow;
mod hits;
mod judge;
mod keeper;
mod listen;
mod look;
mod marks;
mod opening;
mod own;
mod passage;
mod place;
mod room;
mod service;
mod shared;
mod similar;
mod spaces;
#[cfg(test)]
mod stale_tests;
#[cfg(test)]
mod testing;
mod wanted;

pub use again::read_pages_again;
pub use service::Search;

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{
    ApiErrorCode, IndexProgress, SearchIndexInfo, SearchRequest, SearchResponse, WorkspaceId,
};
use zettel_db::Scope;

use crate::app_error::AppError;
use crate::auth::{AnyMemberAsking, PageScoped, Scoped, WorkspaceAdmin};
use crate::error::Refusals;
use crate::http::{Body, Place};
use crate::{ApiError, AppState, Lane};
use desk::{Progress, Rebuild, Report, Standing};

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new()
        .routes(routes!(search_pages))
        .routes(routes!(get_search_state))
        .routes(routes!(rebuild_search))
}

/// Finds pages by words, place, tag, person or date, up to 20 at a time.
///
/// It finds only pages that the caller can see. Every field may be left out, and a page has to fit all that are there.
/// Without `text` it lists the pages that were edited last. Of the things in one list a page has to fit one: `{"text":
/// "invoice", "tags": ["Taxes", "2026"], "edited_from": "2026-12-01"}` finds pages with either tag. Something that the
/// caller cannot see fits no page, but a name in `tags` or `created_by` that is none is refused. `spaces` in the answer are
/// spaces that are called so: `get_page_tree` shows what is in one. A day is one in UTC, and either end may
/// stand alone. A POST, so that no address says what somebody looks for. To go on, send the same search with the `next`
/// of the answer as its `after`. `bad_request`: there is no tag of that name, several people are called that, a list names
/// more than 20 things, or `after` is from another search. `not_found`: nobody is called that. `search_too_broad`: it matches too much to look through.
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
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    request_body = SearchRequest,
    responses(
        (status = 200, description = "One part of the results", body = SearchResponse),
        Refusals,
        (status = 422, response = ApiError),
    )
)]
pub(crate) async fn search_pages(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMemberAsking>,
    place: Place,
    Body(search): Body<SearchRequest>,
) -> Result<Json<SearchResponse>, AppError> {
    // It keeps its place meanwhile: nothing else says how many may wait there at the same time.
    let own = own::wait(state.search(), &scope).await?;
    // Searches have a line of their own. Somebody whose searches take long can still open a page.
    place.give_back();
    Ok(Json(flow::search(&state, &scope, search, own).await?))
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
) -> Result<Json<SearchIndexInfo>, AppError> {
    Ok(Json(info(&state, &scope).await?))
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<WorkspaceAdmin>,
) -> Result<(StatusCode, Json<SearchIndexInfo>), AppError> {
    let search = state.search();
    // There has to be one that answers until then.
    if search.report(scope.workspace_id()).await?.rebuild != Rebuild::No {
        return Err(AppError::refused(
            ApiErrorCode::Conflict,
            "the index is being made already",
        ));
    }
    state.db().ask_for_new_index(&scope).await?;
    // If somebody else was faster, that one is as good.
    search.desk(scope.workspace_id()).ask_for_rebuild();
    Ok((StatusCode::ACCEPTED, Json(info(&state, &scope).await?)))
}

/// Never all of it.
fn percent(done: u32, all: u32) -> u32 {
    let percent = u64::from(done) * 100 / u64::from(all.max(1));
    u32::try_from(percent.min(99)).unwrap_or(99)
}

async fn info(state: &AppState, scope: &Scope) -> Result<SearchIndexInfo, AppError> {
    let search = state.search();
    let Report {
        index,
        standing,
        rebuild,
        written,
    } = search.report(scope.workspace_id()).await?;
    let looked_at = Arc::clone(&index);
    let size = search
        .shared
        .cpu
        .run(Lane::Search, move || looked_at.size());
    let size = size
        .await?
        .map_err(|broken| AppError::SearchUnavailable(broken.into()))?;
    // Far more than any index has.
    let number = |count: u64| u32::try_from(count).unwrap_or(u32::MAX);
    let building = |Progress { done, all }: Progress| {
        let number = |count: usize| u32::try_from(count).unwrap_or(u32::MAX);
        IndexProgress::Building {
            percent: percent(number(done), number(all)),
        }
    };
    Ok(SearchIndexInfo {
        state: match (rebuild, standing) {
            (Rebuild::Running(progress), _) | (Rebuild::No, Standing::Behind { progress, .. }) => {
                building(progress)
            }
            (Rebuild::Wanted, _) => building(Progress { done: 0, all: 1 }),
            (Rebuild::No, Standing::Whole) => IndexProgress::Ready,
        },
        size_kib: number(size.bytes / 1024),
        written_at: written,
    })
}

#[cfg(test)]
mod tests {
    use super::percent;

    #[test]
    fn a_part_of_the_pages_is_never_all_of_them() {
        for (done, all, expected) in [
            (0, 0, 0),
            (0, 5, 0),
            (1, 3, 33),
            (5, 5, 99),
            (999, 1000, 99),
            (u32::MAX, 1, 99),
        ] {
            assert_eq!(percent(done, all), expected);
        }
    }
}
