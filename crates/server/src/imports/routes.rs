//! Looking at imports, starting and cancelling them.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use serde::Deserialize;
use zettel_api::{
    Import, ImportId, ImportItemFilter, ImportItems, ItemOrdinal, StartImport, WorkspaceId,
};

use crate::app_error::AppError;
use crate::auth::{FullMemberSession, Scoped};
use crate::error::Refusals;
use crate::http::{Body, PathParams, Query};
use crate::{ApiError, AppState};

/// `{import_id}` in the path, with the workspace left to `Scoped`.
#[derive(Debug, Deserialize)]
pub(crate) struct ImportPath {
    import_id: ImportId,
}

/// `?state=&after=`
#[derive(Debug, Deserialize)]
pub(crate) struct WhichItems {
    state: Option<ImportItemFilter>,
    after: Option<ItemOrdinal>,
}

/// Lists the imports of the caller, newest first; an admin gets those of everybody.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/imports",
    tag = "imports",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 200, description = "The imports", body = [Import]),
        Refusals,
    )
)]
pub(crate) async fn list_imports(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<FullMemberSession>,
) -> Result<Json<Vec<Import>>, AppError> {
    Ok(Json(state.db().imports(&scope).await?))
}

/// Shows how far an import is, and what it does or would do.
///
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

/// Lists the notes of an import and what becomes of each, 500 at a time.
///
/// One of somebody else is `not_found`, unless the caller is an admin.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}/items",
    tag = "imports",
    extensions(("x-audience" = json!("full_member")), ("x-token" = json!("none"))),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
        ("state" = Option<ImportItemFilter>, Query, description = "Only those in this state; left out for all"),
        ("after" = Option<ItemOrdinal>, Query, description = "The `next` of the part before this one; left out for the first part"),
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
    Query(which): Query<WhichItems>,
) -> Result<Json<ImportItems>, AppError> {
    let WhichItems { state: only, after } = which;
    let items = state.db().import_items(&scope, import_id, only, after);
    Ok(Json(items.await?))
}

/// Starts an import that is ready, and goes on with it after the answer.
///
/// It takes `edit` on the page or the space it goes in. Everything is put under one new page there. `conflict`:
/// the import is not ready. `import_running`: another one is running in the workspace. `page_trashed`: the
/// parent is in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/imports/{import_id}/start",
    tag = "imports",
    extensions(
        ("x-audience" = json!("full_member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("add")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("import_id" = ImportId, Path),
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
    Body(start): Body<StartImport>,
) -> Result<Json<Import>, AppError> {
    let started = state.db().start_import(&scope, import_id, &start);
    Ok(Json(started.await?))
}

/// Cancels an import, and keeps the pages that it has made already.
///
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
