//! Putting files on a page.

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use utoipa::openapi::RefOr;
use utoipa::openapi::schema::{KnownFormat, ObjectBuilder, Schema, SchemaFormat, Type};
use utoipa::{PartialSchema, ToSchema};
use zettel_api::{CopiedFile, CopyFiles, FileName, PageId, StoredFile, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};
use crate::pages::PagePath;
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// `?name=`
#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    name: FileName,
}

/// The body of an upload in the document.
struct FileBytes;

impl PartialSchema for FileBytes {
    fn schema() -> RefOr<Schema> {
        let bytes = ObjectBuilder::new()
            .schema_type(Type::String)
            .format(Some(SchemaFormat::KnownFormat(KnownFormat::Binary)));
        bytes.build().into()
    }
}

impl ToSchema for FileBytes {}

/// Uploads a file to a page.
///
/// The body is the file itself, and `Content-Length` says how large it is. What kind of file it is, the
/// server finds out by itself. The page does not show it before a block names it. `bad_request`: the length
/// is missing or wrong. `payload_too_large`: the file is larger than this server takes. `quota_exceeded`:
/// the workspace has no room for it. `page_trashed`: the page is in the trash.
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
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
    Query(Named { name: _name }): Query<Named>,
    _file: Bytes,
) -> Result<(StatusCode, Json<StoredFile>), AppError> {
    Err(not_built())
}

/// Copies files of another page to this one.
///
/// It takes `view` on the other page. The copies stay when the originals go. A file that is not on the
/// other page is `not_found`, and nothing is copied then. `forbidden` also for a program that may not
/// share, when other people read this page than the other one. `page_trashed`: this page is in the trash.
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
    State(_state): State<AppState>,
    PageScoped(_scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id: _page_id }): PathParams<PagePath>,
    Body(_copy): Body<CopyFiles>,
) -> Result<Json<Vec<CopiedFile>>, AppError> {
    Err(not_built())
}
