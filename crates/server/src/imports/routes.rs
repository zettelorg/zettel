//! Looking at imports, starting and cancelling them.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    Import, ImportId, ImportItemFilter, ImportItems, ImportList, ImportWarning, PartOf,
    PublicConsent, StartImport, WorkspaceId,
};

use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Publishing, Query};
use crate::{ApiError, AppState};

/// `{import_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct ImportPath {
    import_id: ImportId,
}

/// `?state=&warning=`
#[derive(Debug, Deserialize)]
pub(crate) struct WhichItems {
    state: Option<ImportItemFilter>,
    warning: Option<ImportWarning>,
}

/// Lists the imports of the caller, newest first; an admin gets those of everybody.
///
/// What an import of somebody else is about, an admin does not see: neither what its file is called, nor its labels
/// and notes.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/imports",
    tag = "imports",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        PartOf<ImportList>,
    ),
    responses(
        (status = 200, description = "One part of the imports", body = ImportList),
        Refusals,
    )
)]
pub(crate) async fn list_imports(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    Query(part): Query<PartOf<ImportList>>,
) -> Result<Json<ImportList>, AppError> {
    Ok(Json(state.db().imports(&scope, part).await?))
}

/// Shows how far an import is, and what it does or would do.
///
/// Nothing tells a client that this has changed, so whoever waits for it asks again: every two seconds is enough
/// while it is `uploading`, `analysing` or `running`. The others change by what people do.
/// One of somebody else is `not_found`, unless the caller is an admin.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}",
    tag = "imports",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
    ),
    responses(
        (status = 200, description = "The import", body = Import),
        Refusals,
    )
)]
pub(crate) async fn get_import(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ImportPath { import_id }): PathParams<ImportPath>,
) -> Result<Json<Import>, AppError> {
    Ok(Json(state.db().import(&scope, import_id).await?))
}

/// Lists the notes of an import and what becomes of each.
///
/// One of somebody else is `not_found`, unless the caller is an admin, who does not see which notes they are.
/// With some warnings a note says what they are about, in `details`: the address of a link, the name of a picture, the
/// beginning of a comment. It is text from the export, and is gone with `delete_import_record`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}/items",
    tag = "imports",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
        ("state" = Option<ImportItemFilter>, Query, description = "Only those in this state; left out for all"),
        ("warning" = Option<ImportWarning>, Query, description = "Only those with this warning; left out for all"),
        PartOf<ImportItems>,
    ),
    responses(
        (status = 200, description = "One part of the notes", body = ImportItems),
        Refusals,
    )
)]
pub(crate) async fn list_import_items(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ImportPath { import_id }): PathParams<ImportPath>,
    Query(part): Query<PartOf<ImportItems>>,
    Query(which): Query<WhichItems>,
) -> Result<Json<ImportItems>, AppError> {
    let only = (which.state, which.warning);
    let items = state.db().import_items(&scope, import_id, only, part);
    Ok(Json(items.await?))
}

/// Starts an import that is ready, and goes on with it after the answer.
///
/// It takes `edit` on the page or the space it goes in, and only whoever has uploaded it can do it: for an admin who sees it, it is `not_your_import`. Everything
/// is put under one new page there. Notes that the caller has imported before are not imported again, unless
/// their page is gone. `conflict`: the import is not ready, or the workspace would have more than 5,000 tags.
/// `bad_request`: a label is not in the report. `import_running`: another one is running in the workspace.
/// `quota_exceeded`: the workspace has no room for the files. `page_trashed`: the parent is in the trash.
/// `would_be_public`: a public link would show everything that is imported there.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}/start",
    tag = "imports",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
        ("public" = Option<PublicConsent>, Query, description = "`accept` if anybody may read it afterwards, because a public link of a page above shows it. Without that it is refused then. It is ignored from a program"),
    ),
    request_body = StartImport,
    responses(
        (status = 200, description = "The import, which is running", body = Import),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn start_import(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ImportPath { import_id }): PathParams<ImportPath>,
    Query(Publishing { public }): Query<Publishing>,
    Body(start): Body<StartImport>,
) -> Result<Json<Import>, AppError> {
    let scope = scope.publishing(public);
    let started = state.db().start_import(&scope, import_id, &start);
    Ok(Json(started.await?))
}

/// Cancels an import, and keeps the pages that it has made already.
///
/// It can be one that is still being uploaded or analysed, one that waits to be started, or one that runs. Then
/// it is `cancelled`, and can still be looked at.
/// One that is over stays as it is. One of somebody else is `not_found`, unless the caller is an admin.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}",
    tag = "imports",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
    ),
    responses(
        (status = 204, description = "It makes no more pages"),
        Refusals,
    )
)]
pub(crate) async fn cancel_import(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ImportPath { import_id }): PathParams<ImportPath>,
) -> Result<StatusCode, AppError> {
    state.db().cancel_import(&scope, import_id).await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes what is kept of the export with an import that is over: what Trilium says of each note, without its content, and what
/// the warnings of the report are about.
///
/// It is kept for labels with values and relations, which pages cannot show yet. Without it they can only be had by
/// importing the export again. The pages stay, and so does the list of the notes with the page of each: another import
/// of the same export makes none of them twice, and keeps what is deleted here again for the notes that it finds.
/// `conflict`: the import is not over. One of somebody else is `not_found`, unless the caller is an admin.
#[utoipa::path(
    delete,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}/record",
    tag = "imports",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("destroy")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
    ),
    responses(
        (status = 204, description = "It counts for nothing any more"),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn delete_import_record(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
    PathParams(ImportPath { import_id }): PathParams<ImportPath>,
) -> Result<StatusCode, AppError> {
    state.db().delete_import_record(&scope, import_id).await?;
    Ok(StatusCode::NO_CONTENT)
}
