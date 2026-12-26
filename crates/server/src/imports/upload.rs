//! Taking an archive.

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{FileName, Import, WorkspaceId};

use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{FileBytes, Place, Query};
use crate::stub::not_built;
use crate::{ApiError, AppState};

/// `?name=`
#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    name: FileName,
}

/// Uploads an export of Trilium, a ZIP with the notes as HTML, and has it analysed.
///
/// The body is the file itself, and `Content-Length` says how large it is. Nothing becomes a page before the
/// import is started. `import_running`: the caller has one already that is not started. `bad_request`: the
/// length is missing or wrong. `payload_too_large`: the file is larger than this server takes.
/// `quota_exceeded`: the workspace has no room for it.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/imports",
    tag = "imports",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("add")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("name" = FileName, Query, description = "What the file is called"),
    ),
    request_body(content = inline(FileBytes), content_type = "application/octet-stream", description = "The ZIP"),
    responses(
        (status = 201, description = "The import, which is being analysed", body = Import),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn upload_import(
    State(_state): State<AppState>,
    Scoped(_scope, _): Scoped<FullMemberSession>,
    Query(Named { name: _name }): Query<Named>,
    place: Place,
    _file: Bytes,
) -> Result<(StatusCode, Json<Import>), AppError> {
    // The file may take minutes.
    place.give_back();
    Err(not_built())
}
