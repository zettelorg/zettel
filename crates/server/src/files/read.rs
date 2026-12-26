//! The files of a page, and what is in them.

use axum::Json;
use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, Method, header};
use axum::response::{IntoResponse as _, Response};
use serde::Deserialize;
use zettel_api::{AccessLevel, FileDisposition, FileId, FileList, PageId, WorkspaceId};

use super::download::Download;
use super::serve::serve;
use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{PathParams, Place, Query};
use crate::pages::PagePath;

/// `{page_id}` and `{file_id}` in the path, with the workspace left to `PageScoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct FilePath {
    page_id: PageId,
    file_id: FileId,
}

/// `?disposition=`
#[derive(Debug, Deserialize)]
pub(crate) struct Shown {
    disposition: Option<FileDisposition>,
}

/// `?after=`
#[derive(Debug, Deserialize)]
pub(crate) struct AfterFile {
    after: Option<FileId>,
}

/// Lists up to 500 files of a page, oldest first.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/files",
    tag = "files",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("after" = Option<FileId>, Query, description = "The `next` of the part before this one, which is the last id of the part before; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the files", body = FileList),
        Refusals,
    )
)]
pub(crate) async fn list_files(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(AfterFile { after }): Query<AfterFile>,
) -> Result<Json<FileList>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    Ok(Json(state.db().page_files(&page.await?, after).await?))
}

/// Downloads a file of a page, or a part of it.
///
/// A `Range` header asks for a part, and `If-None-Match` with the `ETag` of an earlier answer for nothing
/// if the file is still the same. A file of another page is `not_found`. `rate_limited`: 64 files at a time.
/// The connection ends early for somebody whose access was taken away meanwhile.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/files/{file_id}",
    tag = "files",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-level" = json!("view")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("file_id" = FileId, Path),
        ("disposition" = Option<FileDisposition>, Query, description = "What the browser does with it; `attachment` if left out, and always for a document and an SVG"),
    ),
    responses(
        (status = 200, description = "The file", content(("application/octet-stream"))),
        (status = 206, description = "The part that was asked for", content(("application/octet-stream"))),
        (status = 304, description = "The caller has it already"),
        Refusals,
        (status = 416, description = "The file has no such part"),
    )
)]
pub(crate) async fn download_file(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(FilePath { page_id, file_id }): PathParams<FilePath>,
    Query(Shown { disposition }): Query<Shown>,
    method: Method,
    mut headers: HeaderMap,
    place: Place,
) -> Result<Response, AppError> {
    let db = state.db();
    // Each time, also for somebody who has the file already.
    let page = db.page_access(&scope, page_id, AccessLevel::View).await?;
    let file = db.file_on_page(&page, file_id).await?;
    let disposition = disposition.unwrap_or(FileDisposition::Attachment);
    let is_for_headers = method == Method::HEAD;
    if is_for_headers {
        // It is about the whole file.
        headers.remove(header::RANGE);
    }
    let served = serve(&file, disposition, &headers)?;
    let body = match served.bytes {
        Some(range) if !is_for_headers => {
            // Pictures that wait must not hold up what somebody clicks on.
            place.give_back();
            let turn = state.files().download(scope.user_id()).await?;
            Download::new(db, page, &file, range, turn).body()
        }
        Some(_) | None => Body::empty(),
    };
    Ok((served.status, served.headers, body).into_response())
}
