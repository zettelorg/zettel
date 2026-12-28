//! The routes that give out an export.

use axum::extract::State;
use axum::http::{HeaderValue, header};
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use zettel_api::{AccessLevel, ExportFormat, FileDisposition, PageId, SpaceId, WorkspaceId};
use zettel_db::{PagePlace, Refusal, Scope};
use zettel_export::Archive;

use super::stream::Export;
use super::tree::{Begun, Wanted, begin};
use crate::app_error::AppError;
use crate::auth::{AnyMember, FullMember, PageScoped};
use crate::error::Refusals;
use crate::files::content_disposition;
use crate::http::{Haste, PathParams, Place, Query};
use crate::pages::PagePath;
use crate::spaces::SpacePath;
use crate::{ApiError, AppState};

/// `?format=`
#[derive(Debug, Deserialize)]
pub(crate) struct As {
    format: Option<ExportFormat>,
}

/// Downloads all pages of the workspace that the caller can open, as one ZIP.
///
/// Folders are as the tree is, with the files of a page in a folder `_files` below it, and `zettel/` has what
/// Markdown and HTML cannot say (`docs/export.md`). It is written while it is read: the answer has no length,
/// and it is whole only if its last entry is `zettel/export.json`. An admin gets no private page of somebody
/// else. Pages that went away while it ran are named in `Left out.txt`. `rate_limited`: one export at a time for
/// an account, and four on a server. `conflict`: more pages than this server has memory to export at once. The
/// connection ends early, with no end of the archive, for somebody who is no longer let in, for a reader who
/// takes less than 16 KiB a second, and after twelve hours.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/export",
    tag = "exports",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("format" = Option<ExportFormat>, Query, description = "What the pages are written as; `markdown` if left out"),
    ),
    responses(
        (status = 200, description = "The archive", content(("application/zip"))),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn download_workspace_export(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Query(As { format }): Query<As>,
    place: Place,
    line: Haste,
) -> Result<Response, AppError> {
    answer(&state, scope, (Wanted::Workspace, format), (&place, &line)).await
}

/// Downloads the pages of a space that the caller can open, as one ZIP.
///
/// As for the whole workspace, without a folder for the space. `not_found`: the caller cannot open the space.
/// A guest has pages and no spaces: the export of the workspace has all of theirs.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/spaces/{space_id}/export",
    tag = "exports",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("space_id" = SpaceId, Path),
        ("format" = Option<ExportFormat>, Query, description = "What the pages are written as; `markdown` if left out"),
    ),
    responses(
        (status = 200, description = "The archive", content(("application/zip"))),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn download_space_export(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<FullMember>,
    PathParams(SpacePath { space_id }): PathParams<SpacePath>,
    Query(As { format }): Query<As>,
    place: Place,
    line: Haste,
) -> Result<Response, AppError> {
    let wanted = Wanted::space(&state, &scope, space_id).await?;
    answer(&state, scope, (wanted, format), (&place, &line)).await
}

/// Downloads a page and the pages below it that the caller can open, as one ZIP.
///
/// As for the whole workspace, with the page at the top. A page below one that the caller cannot open is not
/// in it. `page_trashed`: the page is in the trash.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/export",
    tag = "exports",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("format" = Option<ExportFormat>, Query, description = "What the pages are written as; `markdown` if left out"),
    ),
    responses(
        (status = 200, description = "The archive", content(("application/zip"))),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn download_page_export(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(As { format }): Query<As>,
    place: Place,
    line: Haste,
) -> Result<Response, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let page = page.await?;
    match page.place() {
        PagePlace::Live => {}
        PagePlace::InTrash => return Err(Refusal::PAGE_TRASHED.into()),
    }
    answer(
        &state,
        scope,
        (Wanted::Page(Box::new(page)), format),
        (&place, &line),
    )
    .await
}

/// Begins the export of what `scope` may read of `wanted`. Whoever calls this has made sure that they can open it.
/// `place` is that of the request among those of its account, and `line` the connection that it came on.
async fn answer(
    state: &AppState,
    scope: Scope,
    (wanted, format): (Wanted, Option<ExportFormat>),
    (place, line): (&Place, &Haste),
) -> Result<Response, AppError> {
    // An export that somebody downloads slowly must not hold up what they click on meanwhile.
    place.give_back();
    let exports = state.exports();
    let turn = exports.turn(scope.user_id(), line).await?;
    let mut kept = exports.memory();
    let wanted = (&wanted, format.unwrap_or_default());
    let Begun { plan, head, name } = begin(state, &scope, wanted, &mut kept).await?;
    let export = Export::new(state, scope, Archive::new(plan, head), (kept, turn));
    let fixed = HeaderValue::from_static;
    let name = content_disposition(FileDisposition::Attachment, &name);
    let name = HeaderValue::try_from(name).map_err(|error| AppError::Internal(error.into()))?;
    let headers = [
        (header::CONTENT_TYPE, fixed("application/zip")),
        (header::CONTENT_DISPOSITION, name),
        // It is as its reader may see things now, and another one may sit at the same browser later.
        (header::CACHE_CONTROL, fixed("private, no-store")),
    ];
    Ok((headers, export.body()).into_response())
}
