//! Pages whose content cannot be read any more.

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AccessLevel, ApiErrorCode, Block, LastGoodBody, PageId, PageVersion, RecoverBody, WorkspaceId,
    WrittenBody,
};
use zettel_collab::StoredBody;
use zettel_db::body::{Beginning, NewBody, NewRevision, PageContent, Recovery, RevisionCause};
use zettel_db::{DbError, Refusal};
use zettel_doc::blocks::{SeedError, read, seed_again};
use zettel_doc::engine::{DocEngine as _, SnapshotError};

use super::memory::{Size, Work};
use super::refused::cannot_write;
use super::stored::{self, Found};
use crate::app_error::AppError;
use crate::auth::{AnyMember, AnyMemberSession, PageScoped, Scoped};
use crate::collab::load;
use crate::error::Refusals;
use crate::http::{Body, PathParams};
use crate::pages::PagePath;
use crate::{ApiError, AppState, Lane};

/// Gets the last content of a damaged page that can still be read.
///
/// `conflict`: the page is not damaged. `not_found`: also when nothing readable is left, and the page can
/// only start empty.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/recovery",
    tag = "pages",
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
        (status = 200, description = "What the page can start again with", body = LastGoodBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn get_page_recovery(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<LastGoodBody>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let page = page.await?;
    match stored::look(&state, &page).await? {
        Found::Whole(_) => Err(NOT_DAMAGED.into()),
        Found::Damaged(_) => {
            let offered = state.db().last_good(&page.body()).await?;
            Ok(Json(offered.ok_or(NOTHING_LEFT)?))
        }
    }
}

/// Starts a damaged page again with the content that was offered, or empty.
///
/// What could not be read is kept in the database, and what could is a version of the page, also if it begins empty. `conflict`: the page is not damaged, or another version
/// is offered by now. `page_trashed`: the page is in the trash.
#[utoipa::path(
    post,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/body/recover",
    tag = "pages",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("none")),
        ("x-effect" = json!("change")),
        ("x-level" = json!("edit")),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
        ("page_id" = PageId, Path),
    ),
    request_body = RecoverBody,
    responses(
        (status = 200, description = "The version it starts with", body = WrittenBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn recover_page(
    State(state): State<AppState>,
    Scoped(scope, _): Scoped<AnyMemberSession>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
    Body(RecoverBody { from }): Body<RecoverBody>,
) -> Result<Json<WrittenBody>, AppError> {
    let page = state.db().text_to_change(&scope, page_id).await?;
    let body = page.body();
    let damaged = match stored::look(&state, &page).await? {
        Found::Whole(_) => return Err(NOT_DAMAGED.into()),
        Found::Damaged(damaged) => damaged,
    };
    let store = state.collab().store().ok_or_else(cannot_write)?;
    let offered = match (state.db().last_good(&body).await, from) {
        // There is something that this version cannot read. Then beginning without it is the only way out.
        (Err(DbError::Internal(error)), None) => {
            tracing::warn!(?error, page = ?page_id.0, "nothing is kept of a page that begins empty");
            None
        }
        (offered, _) => offered?,
    };
    let kept = offered.as_ref().map(|good| NewRevision {
        at: good.version.on(page_id).into(),
        cause: RevisionCause::BeforeRestart,
        content: PageContent::new(good.blocks.clone()),
    });
    let (beginning, blocks) = match from {
        None => (Beginning::Empty, Vec::new()),
        Some(from) => {
            let good = offered.filter(|good| good.version == from);
            let good = good.ok_or(OTHER_VERSION)?;
            (Beginning::AsItWas(good.at), good.blocks)
        }
    };
    let takes = Work::Anew.takes(Size::of_blocks(&blocks));
    let claim = state.content_memory().claim(scope.user_id(), takes).await?;
    let made = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        begin_again(&blocks)
    });
    let new = made.await?.map_err(|error| {
        let error = anyhow::Error::from(error);
        AppError::Internal(error.context("what was offered makes no page"))
    })?;
    // Nobody may have seen it before.
    store.mark_damaged(body, damaged).await?;
    let recovery = Recovery {
        damaged: damaged.generation,
        with: beginning,
        // Whoever begins without text may not know what others could still read.
        kept,
    };
    let begun = store.recover_body(&scope, page_id, recovery, new).await?;
    let version = PageVersion::of(page_id, begun.ok_or(NOT_DAMAGED)?.into());
    Ok(Json(WrittenBody { version }))
}

const NOT_DAMAGED: Refusal = Refusal::new(ApiErrorCode::Conflict, "this page is not damaged");

const NOTHING_LEFT: Refusal = Refusal::new(
    ApiErrorCode::NotFound,
    "nothing of this page can be read any more, it can only begin again without text",
);

const OTHER_VERSION: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "another version of this page is offered now: look at it first",
);

/// The new document of a page, and what is in it.
fn begin_again(blocks: &[Block]) -> Result<NewBody, SeedError> {
    let snapshot = seed_again(blocks)?;
    let stored = StoredBody {
        snapshot: Some(snapshot.as_bytes().to_vec().into()),
        log: Vec::new(),
    };
    let tree = load(&stored).map_err(SnapshotError::from)?.tree()?;
    let content = PageContent::new(read(&tree));
    Ok(NewBody { snapshot, content })
}
