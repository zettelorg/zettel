//! Putting files on a page.

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use tracing::Instrument as _;
use zettel_api::{
    AccessLevel, CopiedFileList, CopyFiles, FileName, PageId, ShowFile, UploadedFile, WorkspaceId,
};

use super::put::{Showing, put};
use super::receive;
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::content::may_show;
use crate::error::Refusals;
use crate::http::{Body, FileBytes, PathParams, Place, Query, announced};
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// `?name=&show=`
#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    name: FileName,
    #[serde(default)]
    show: ShowFile,
}

/// Puts a file on a page.
///
/// The body is the file itself, and `Content-Length` says how large it is. What kind of file it is, the
/// server finds out by itself. The page shows it at its end with `show`, and otherwise not before a block names it:
/// `markdown` in the answer is the line for that. If the file is stored and the page cannot show it, the error says why,
/// and names the file and the line. `bad_request`: the length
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
        ("x-mcp" = json!("core")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("name" = FileName, Query, description = "What the file is called"),
        ("show" = Option<ShowFile>, Query, description = "Whether the page shows the file, as its last block; left out, it does not"),
    ),
    request_body(content = inline(FileBytes), content_type = "application/octet-stream", description = "The file"),
    responses(
        (status = 201, description = "The file", body = UploadedFile),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn upload_file(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Named { name, show }): Query<Named>,
    headers: HeaderMap,
    place: Place,
    file: Bytes,
) -> Result<(StatusCode, Json<UploadedFile>), AppError> {
    let showing = Showing::of(show);
    let page = match showing {
        Showing::NotYet => {
            let page = state.db().page_access(&scope, page_id, AccessLevel::Edit);
            page.await?
        }
        Showing::AtTheEnd => may_show(&state, &scope, page_id).await?,
    };
    let size = announced(&headers)?;
    // The file may take minutes, and so may waiting for a turn.
    place.give_back();
    // A task, so that the page shows a file that is there: see `put.rs`. If its sender leaves before that, the bytes break off,
    // and the task ends as well. What waits for the last sockets when the server stops waits for this too.
    let tasks = state.sockets().clone();
    let putting = async move {
        let begin = state.db().begin_upload(&page, name, size);
        let arriving = receive(&state, scope.user_id(), (size, file), begin);
        put(&state, &page, showing, Box::pin(arriving)).await
    };
    let file = tasks.spawn(putting.in_current_span()).await;
    let file = file.map_err(|gone| AppError::Internal(gone.into()))??;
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
        (status = 200, description = "The copies, in the order of the request", body = CopiedFileList),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn copy_files(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(copy): Body<CopyFiles>,
) -> Result<Json<CopiedFileList>, AppError> {
    let db = state.db();
    // The one that is written to comes first, as for every other change of a page.
    db.page_access(&scope, page_id, AccessLevel::Edit).await?;
    let from = db.page_access(&scope, copy.from_page_id, AccessLevel::View);
    let copied = db.copy_files(&from.await?, &copy.file_ids, page_id).await?;
    Ok(Json(copied.into()))
}
