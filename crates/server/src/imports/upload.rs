//! Taking an archive.

use axum::Json;
use axum::body::Body as Bytes;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use serde::Deserialize;
use zettel_api::{FileName, Import, WorkspaceId};
use zettel_db::DbError;
use zettel_db::files::BlobRef;
use zettel_db::imports::ImportUpload;

use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::files::{Arriving, receive};
use crate::http::{FileBytes, Place, Query, announced};
use crate::{ApiError, AppState};

impl Arriving for ImportUpload {
    fn blob(&self) -> &BlobRef {
        Self::blob(self)
    }

    /// Whoever sends an archive says how large it is, and room for that is taken before.
    async fn make_room(&self, _: u64) -> Result<(), DbError> {
        Ok(())
    }
}

/// `?name=`
#[derive(Debug, Deserialize)]
pub(crate) struct Named {
    name: FileName,
}

/// Uploads an export of Trilium, a ZIP with the notes as HTML, and has it analysed.
///
/// The body is the file itself, and `Content-Length` says how large it is. Nothing becomes a page before the
/// import is started. `import_running`: the caller has one already that is not started. `bad_request`: the
/// length is missing or wrong, or the file comes too slowly. `payload_too_large`: the file is larger than this
/// server takes for an import. `quota_exceeded`: the workspace has no room for it. `conflict`: the import was
/// cancelled meanwhile. `rate_limited`: send three files at a time.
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
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    Query(Named { name }): Query<Named>,
    headers: HeaderMap,
    place: Place,
    file: Bytes,
) -> Result<(StatusCode, Json<Import>), AppError> {
    let size = announced(&headers)?;
    // The file may take hours.
    place.give_back();
    let (db, user) = (state.db(), scope.user_id());
    let begin = db.begin_import(&scope, &name, size);
    let (upload, stored) = receive(&state, user, (size.into(), file), begin).await?;
    let import = db.finish_import_upload(&scope, upload, stored).await?;
    Ok((StatusCode::CREATED, Json(import)))
}
