//! Older versions of a page, for whoever may edit it.
//!
//! All of it asks for a [`PageHistory`] first. So whoever may not edit the page hears the same of a version that is there
//! as of one that is not.

use axum::Json;
use axum::extract::State;
use serde::Deserialize;
use zettel_api::{
    Block, CompareWith, KeptVersion, PageId, PageVersion, RenameVersion, VersionBody,
    VersionChanges, VersionId, VersionList, VersionMarkdown, WorkspaceId,
};
use zettel_db::Scope;
use zettel_db::body::{PageHistory, VersionText};
use zettel_doc::blocks::compare;
use zettel_doc::markdown::Rendered;

use super::memory::{Claim, Size, Work, claim, whose};
use super::reading::rendered;
use super::stored::{self, Content};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::{Before, Body, PathParams, Query};
use crate::pages::PagePath;
use crate::{ApiError, AppState, Lane};

/// `{page_id}` and `{version_id}` in the path, with the workspace left to `PageScoped`.
#[derive(Debug, Deserialize)]
pub(super) struct VersionPath {
    pub(super) page_id: PageId,
    pub(super) version_id: VersionId,
}

/// `?with=`
#[derive(Debug, Deserialize)]
pub(crate) struct With {
    with: Option<CompareWith>,
}

/// The memory that it takes to read a version and to make something of it.
pub(super) fn takes(text: &VersionText) -> usize {
    Work::Blocks.takes(Size::of_json(text.json()))
}

async fn blocks_of(
    state: &AppState,
    scope: &Scope,
    text: VersionText,
) -> Result<(Vec<Block>, Claim), AppError> {
    let claim = claim(state, whose(scope), takes(&text)).await?;
    Ok((text.blocks().await?, claim))
}

/// Lists up to 50 older versions of a page, newest first.
///
/// The first one is kept some seconds after the first words. Then one is kept about every ten minutes while people write,
/// when all have left, and before something replaces the text. As they get older fewer and fewer are left, but for the
/// newest one and those with a name. A page in the trash is `not_found` here.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/versions",
    tag = "versions",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("before" = Option<PageVersion>, Query, description = "The `next` of the part before this one; left out for the first part"),
    ),
    responses(
        (status = 200, description = "One part of the versions", body = VersionList),
        Refusals,
    )
)]
pub(crate) async fn list_versions(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Query(Before { before }): Query<Before<PageVersion>>,
) -> Result<Json<VersionList>, AppError> {
    let page = state.db().page_history(&scope, page_id).await?;
    Ok(Json(state.db().versions(&page, before).await?))
}

/// Gets an older version of a page as blocks.
///
/// Its pictures and files are still files of the page.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}",
    tag = "versions",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("version_id" = VersionId, Path),
    ),
    responses(
        (status = 200, description = "The version", body = VersionBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn get_version(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(VersionPath {
        page_id,
        version_id,
    }): PathParams<VersionPath>,
) -> Result<Json<VersionBody>, AppError> {
    let page = state.db().page_history(&scope, page_id).await?;
    let version = state.db().version(&page, version_id).await?.version;
    let text = state.db().version_text(&page, version_id).await?;
    let (blocks, _claim) = blocks_of(&state, &scope, text).await?;
    Ok(Json(VersionBody { version, blocks }))
}

/// Reads an older version of a page as Markdown.
///
/// Pages and people in it are called what the caller can see today. `conflict`: the version is too large for Markdown.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/markdown",
    tag = "versions",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("version_id" = VersionId, Path),
    ),
    responses(
        (status = 200, description = "The version", body = VersionMarkdown),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn read_version(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(VersionPath {
        page_id,
        version_id,
    }): PathParams<VersionPath>,
) -> Result<Json<VersionMarkdown>, AppError> {
    let page = state.db().page_history(&scope, page_id).await?;
    let version = state.db().version(&page, version_id).await?.version;
    let text = state.db().version_text(&page, version_id).await?;
    let (blocks, claim) = blocks_of(&state, &scope, text).await?;
    let Rendered { markdown, lost, .. } = rendered(&state, &scope, blocks, claim).await?;
    Ok(Json(VersionMarkdown {
        version,
        markdown,
        loses: lost.into_iter().collect(),
    }))
}

/// Compares an older version of a page with the one before it, or with the page now, block by block.
///
/// Blocks belong together as they do when the version is restored. `page_damaged`: the content of the page cannot be
/// read now.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/changes",
    tag = "versions",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("version_id" = VersionId, Path),
        ("with" = Option<CompareWith>, Query, description = "`before`, also if left out: what the version before it has become in this one. `now`: what this one has become since"),
    ),
    responses(
        (status = 200, description = "All blocks, with what has become of each", body = VersionChanges),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn get_version_changes(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(VersionPath {
        page_id,
        version_id,
    }): PathParams<VersionPath>,
    Query(With { with }): Query<With>,
) -> Result<Json<VersionChanges>, AppError> {
    let page = state.db().page_history(&scope, page_id).await?;
    let pair = match with.unwrap_or(CompareWith::Before) {
        CompareWith::Before => with_the_one_before(&state, &page, version_id).await?,
        CompareWith::Now => with_the_page(&state, &page, version_id).await?,
    };
    let Pair {
        older,
        newer,
        claim,
    } = pair;
    let compared = state.cpu().run(Lane::Interactive, move || {
        let changes = compare(&older, &newer);
        drop((older, newer, claim));
        changes
    });
    let blocks = compared.await?;
    Ok(Json(VersionChanges { blocks }))
}

/// Two texts of a page to compare, with the memory for both.
struct Pair {
    older: Vec<Block>,
    newer: Vec<Block>,
    claim: Claim,
}

async fn with_the_one_before(
    state: &AppState,
    page: &PageHistory,
    version: VersionId,
) -> Result<Pair, AppError> {
    let db = state.db();
    let before = db.version(page, version).await?.before;
    let newer = db.version_text(page, version).await?;
    let older = match before {
        Some(before) => Some(db.version_text(page, before).await?),
        None => None,
    };
    let bytes = takes(&newer) + older.as_ref().map_or(0, takes);
    let claim = claim(state, whose(page.page().scope()), bytes).await?;
    Ok(Pair {
        older: match older {
            Some(older) => older.blocks().await?,
            None => Vec::new(),
        },
        newer: newer.blocks().await?,
        claim,
    })
}

async fn with_the_page(
    state: &AppState,
    page: &PageHistory,
    version: VersionId,
) -> Result<Pair, AppError> {
    let older = state.db().version_text(page, version).await?;
    let read = stored::read_to_change(state, page.page(), takes(&older)).await?;
    let (Content { blocks: newer, .. }, claim) = read;
    Ok(Pair {
        older: older.blocks().await?,
        newer,
        claim,
    })
}

/// Gives an older version of a page a name, or takes the name away.
///
/// `name` as `""` takes it away. A version with a name is kept as long as the page. Without one it can be deleted because of its age, within the
/// hour.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/versions/{version_id}/name",
    tag = "versions",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("write")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
        ("version_id" = VersionId, Path),
    ),
    request_body = RenameVersion,
    responses(
        (status = 200, description = "The version as it is now", body = KeptVersion),
        Refusals,
    )
)]
pub(crate) async fn rename_version(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(VersionPath {
        page_id,
        version_id,
    }): PathParams<VersionPath>,
    Body(RenameVersion { name }): Body<RenameVersion>,
) -> Result<Json<KeptVersion>, AppError> {
    let name = Option::from(name);
    let db = state.db();
    let renamed = db.rename_version(&scope, page_id, version_id, name.as_ref());
    Ok(Json(renamed.await?))
}
