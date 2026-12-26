//! Putting files on a page.

use std::time::Duration;

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use tokio_util::sync::CancellationToken;
use zettel_api::{
    AccessLevel, ApiErrorCode, CopiedFile, CopyFiles, FileName, PageId, StoredFile, WorkspaceId,
};
use zettel_db::PageAccess;

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, Chunks, FileBytes, PathParams, Place, Query, announced};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// How long an upload may go on once the server is told to stop. The connection is cut off soon after that.
const LAST_MOMENT: Duration = Duration::from_secs(4);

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
    let stored = tokio::select! {
        stored = receive(&state, &page, name, (size, file)) => stored?,
        () = too_late(state.shutdown()) => {
            let message = "the server is stopping, send the file again in a moment";
            return Err(AppError::refused(ApiErrorCode::Unavailable, message));
        }
    };
    Ok((StatusCode::CREATED, Json(stored)))
}

/// Waits for a turn, and then for all of the file.
async fn receive(
    state: &AppState,
    page: &PageAccess,
    name: FileName,
    (size, bytes): (u64, Bytes),
) -> Result<StoredFile, AppError> {
    let mut chunks = Chunks::new(bytes, size, state.cpu().clone());
    let _turn = tokio::select! {
        // Whether there is room comes before what is wrong with the file.
        biased;
        turn = state.files().upload(page.scope().user_id()) => turn?,
        // Whoever has gone away waits for nothing.
        gone = chunks.breaks_off() => return Err(gone.into()),
    };
    // Whatever happens from here on, what was stored goes when `upload` does.
    let upload = state.db().begin_upload(page, name, size).await?;
    let blob = upload.blob();
    blob.store().put(blob, chunks.pieces()).await?;
    Ok(state.db().finish_upload(upload, chunks.stored()?).await?)
}

/// Ends a while after the server was told to stop, when there is still time to clean up and to answer.
async fn too_late(stopping: &CancellationToken) {
    stopping.cancelled().await;
    tokio::time::sleep(LAST_MOMENT).await;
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
