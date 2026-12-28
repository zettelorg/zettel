//! Putting files on a page.

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use zettel_api::{AccessLevel, CopiedFile, CopyFiles, FileName, PageId, StoredFile, WorkspaceId};
use zettel_db::files::Upload;

use super::receive;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, FileBytes, PathParams, Place, Query, announced};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `?name=`
#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    name: FileName,
}

/// Uploads a file to a page.
///
/// The body is the file itself, and `Content-Length` says how large it is. What kind of file it is, the
/// server finds out by itself. The page does not show it before a block names it. `bad_request`: the length
/// is missing or wrong, or the file comes too slowly. `payload_too_large`: the file is larger than this server takes. `quota_exceeded`:
/// the workspace has no room for it; every file counts in full, rounded up to 64 KiB, or to a MiB if it is larger than one, also one that is stored already.
/// `page_trashed`: the page is in the trash. `conflict`: the page has 2,000 files already. `rate_limited`: send
/// three files at a time.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/files",
    tag = "files",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("name" = FileName, Query, description = "What the file is called"),
    ),
    request_body(content = inline(FileBytes), content_type = "application/octet-stream", description = "The file"),
    responses(
        (status = 201, description = "The file", body = StoredFile),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn upload_file(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Named { name }): Query<Named>,
    headers: HeaderMap,
    place: Place,
    file: Bytes,
) -> Result<(StatusCode, Json<StoredFile>), AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::Edit);
    let page = page.await?;
    let size = announced(&headers)?;
    // The file may take minutes, and so may waiting for a turn.
    place.give_back();
    let (db, user) = (state.db(), scope.user_id());
    let begin = async || db.begin_upload(&page, name, size).await;
    let (upload, stored) = receive(&state, user, (size, file), begin, Upload::blob).await?;
    let file = db.finish_upload(upload, stored).await?;
    Ok((StatusCode::CREATED, Json(file)))
}

/// Copies files of another page to this one.
///
/// It takes `view` on the other page. The copies stay when the originals go. A file that is not on the
/// other page is `not_found`, and nothing is copied then. `forbidden` also for a program that may not
/// share, when other people read this page than the other one. `page_trashed`: this page is in the trash.
/// `conflict`: it would have more than 2,000 files.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/files/copy",
    tag = "files",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = CopyFiles,
    responses(
        (status = 200, description = "The copies, in the order of the request", body = [CopiedFile]),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn copy_files(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(copy): Body<CopyFiles>,
) -> Result<Json<Vec<CopiedFile>>, AppError> {
    let db = state.db();
    // The one that is written to comes first, as for every other change of a page.
    db.page_access(&scope, page_id, AccessLevel::Edit).await?;
    let from = db.page_access(&scope, copy.from_page_id, AccessLevel::View);
    let copied = db.copy_files(&from.await?, &copy.file_ids, page_id).await?;
    Ok(Json(copied))
}
