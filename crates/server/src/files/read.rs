//! The files of a page, and what is in them.

use axum::Json;
use axum::extract::State;
use axum::response::Response;
use serde::Deserialize;
use zettel_api::{FileDisposition, FileId, PageId, StoredFile, WorkspaceId};

use crate::AppState;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{PathParams, Query};
use crate::pages::PagePath;
use crate::stub::not_built;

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

/// Lists the files of a page, oldest first.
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
    ),
    responses(
        (status = 200, description = "The files", body = [StoredFile]),
        Refusals,
    )
)]
pub(crate) async fn list_files(
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
) -> Result<Json<Vec<StoredFile>>, AppError> {
    Err(not_built())
}

/// Downloads a file of a page, or a part of it.
///
/// A `Range` header asks for a part, and `If-None-Match` with the `ETag` of an earlier answer for nothing
/// if the file is still the same. A file of another page is `not_found`.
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
        ("disposition" = Option<FileDisposition>, Query, description = "What the browser does with it; `attachment` if left out, and always for a document"),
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
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(FilePath {
        page_id: _page_id,
        file_id: _file_id,
    }): PathParams<FilePath>,
    Query(Shown {
        disposition: _disposition,
    }): Query<Shown>,
) -> Result<Response, AppError> {
    Err(not_built())
}
