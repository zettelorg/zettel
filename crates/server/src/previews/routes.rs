//! Asking for previews, and seeing them.

use std::time::Duration;

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    AccessLevel, ApiErrorCode, FetchLinkPreview, LinkPreview, LinkPreviewId, LinkPreviewList,
    LinkPreviewUse, PageId, WorkspaceId,
};
use zettel_db::previews::AskedPreview;

use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberSession, AsInstanceAdmin, PageScoped, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `?after=`
#[derive(Debug, Deserialize)]
pub(crate) struct AfterPreview {
    after: Option<LinkPreviewId>,
}

/// When to come back if too many wait. Each takes some seconds.
const COME_BACK: Duration = Duration::from_secs(10);

/// Lists what the server has found behind links on a page, oldest first and 100 at a time.
///
/// The title and the description of each are words of other sites. `host` is whose server answered, as this server
/// found it. A picture is downloaded like a file of the page. While one is fetched, its state is `waiting`, and
/// `pages_changed` tells when that is over. Where previews are turned off on this server the list is empty, and no
/// picture of one is given out.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/link-previews",
    tag = "previews",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("after" = Option<LinkPreviewId>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the previews", body = LinkPreviewList),
        Refusals,
    )
)]
pub(crate) async fn list_previews(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(AfterPreview { after }): Query<AfterPreview>,
) -> Result<Json<LinkPreviewList>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let page = page.await?;
    Ok(Json(state.db().page_previews(&page, after).await?))
}

/// Has the server fetch what a link leads to, for the first time or once more.
///
/// Only a person at a browser can ask. The answer comes before anything is fetched. What was found the last time
/// is shown until there is something newer. One that waits already is not fetched twice. `forbidden`: also when
/// previews are turned off on this server. `page_trashed`: the page is in the trash. `conflict`: the page has
/// previews of 500 links. `rate_limited`: too many wait, or were asked for.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/link-previews",
    tag = "previews",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = FetchLinkPreview,
    responses(
        (status = 202, description = "The preview, which is waiting", body = LinkPreview),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn fetch_preview(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(FetchLinkPreview { href }): Body<FetchLinkPreview>,
) -> Result<(StatusCode, Json<LinkPreview>), AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::Edit);
    page.await?;
    // Whether they are off is known in one place: there is nothing then that could fetch.
    if state.fetcher().is_none() {
        let message = "link previews are turned off on this server";
        return Err(AppError::refused(ApiErrorCode::Forbidden, message));
    }
    state.limits().preview(scope.user_id())?;
    match state.db().ask_for_preview(&scope, page_id, &href).await? {
        AskedPreview::Waits(preview) => Ok((StatusCode::ACCEPTED, Json(preview))),
        AskedPreview::TooMany => Err(AppError::RateLimited { wait: COME_BACK }),
    }
}

/// How much this server has fetched for previews of links, for whom and on which day.
///
/// It names no link and no site: those are for the people who read the pages.
#[utoipa::path(
    get,
    path = "/api/admin/link-previews",
    tag = "admin",
    extensions(("x-audience" = json!("instance_admin")), ("x-token" = json!("none"))),
    responses(
        (status = 200, description = "The last 90 days", body = LinkPreviewUse),
        Refusals,
    )
)]
pub(crate) async fn get_preview_use(
    State(state): State<AppState>,
    AsInstanceAdmin(admin): AsInstanceAdmin,
) -> Result<Json<LinkPreviewUse>, AppError> {
    Ok(Json(state.db().preview_use(&admin).await?))
}
