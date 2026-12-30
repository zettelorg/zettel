//! The content of a page as blocks.

use std::sync::Arc;

use axum::Json;
use axum::extract::State;
use zettel_api::{
    AccessLevel, Block, BodyWrite, PageBody, PageId, PageVersion, WorkspaceId, WriteBody,
    WrittenBody,
};
use zettel_doc::blocks::{KnownThreads, held};

use super::incoming::PageText;
use super::memory::{Claim, Size, Work, check_new};
use super::stored::{self, Content};
use super::writing::{Change, Expected, Replaced, Wanted, Writing};
use crate::app_error::AppError;
use crate::auth::{AnyMember, PageScoped};
use crate::error::Refusals;
use crate::http::PathParams;
use crate::pages::PagePath;
use crate::{ApiError, AppState};

/// Gets the content of a page as blocks.
///
/// It is what is stored at this moment, also while people edit the page. `page_damaged`: the content
/// cannot be read; the last version that can is at `recovery`.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/body",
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
        (status = 200, description = "The content", body = PageBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn get_page_blocks(
    State(state): State<AppState>,
    PageScoped(scope, _): PageScoped<AnyMember>,
    PathParams(PagePath { page_id }): PathParams<PagePath>,
) -> Result<Json<PageBody>, AppError> {
    let page = state.db().page_access(&scope, page_id, AccessLevel::View);
    let (Content { at, blocks }, _) = stored::read(&state, &page.await?).await?;
    let version = PageVersion::of(page_id, at);
    Ok(Json(PageBody { version, blocks }))
}

/// Writes blocks at the end of a page or under a heading, or in place of all that is there.
///
/// It answers once the change is stored. People who have the page open see it at once, and what they
/// type meanwhile stays. What a `replace` takes away is kept as the version `undo_version_id`: restore it to undo that.
/// `body_changed`: the page is not the version in `expected` any more. `bad_request`
/// also for a block that can only be read, and for a `heading` that the page has not, or more than once. `page_trashed`: the page is in the trash. `page_damaged`: its
/// content has to be recovered first. `payload_too_large`: the request has over 8 MiB, or the page would
/// get too large. `page_busy` (429): nothing was changed, and the same can be sent again.
#[utoipa::path(
    put,
    path = "/api/workspaces/{workspace_id}/pages/{page_id}/body",
    tag = "pages",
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
    ),
    request_body = WriteBody,
    responses(
        (status = 200, description = "The version that has the change", body = WrittenBody),
        Refusals,
        (status = 409, response = ApiError),
    )
)]
pub(crate) async fn write_page_blocks(
    State(state): State<AppState>,
    text: PageText<WriteBody>,
) -> Result<Json<WrittenBody>, AppError> {
    let PageText {
        scope,
        page_id,
        text: write,
        turn,
    } = text;
    let write = BodyWrite::try_from(write)?;
    let (BodyWrite::Append { blocks, .. } | BodyWrite::Replace { blocks, .. }) = &write;
    // They wait for the page to open, so they must not be much.
    check_new(&state, Work::Blocks.takes(Size::of_blocks(blocks)))?;
    let page = Writing::begin(&state, &scope, page_id).await?;
    let on = |read: Option<PageVersion>| read.map(|read| read.on(page_id));
    let (at, undo_version_id) = match write {
        BodyWrite::Append {
            blocks,
            under,
            expected,
        } => {
            let at = page.add(blocks, under, Expected::of(on(expected))).await?;
            (at.unread(), None)
        }
        BodyWrite::Replace { blocks, expected } => {
            let read = on(expected);
            let change = WholePage(blocks);
            let Replaced { at, kept, .. } = page.replace(Expected::of(read), &change).await?;
            // Whoever has not said what they have read may have taken away what they do not know.
            (if read.is_some() { at } else { at.unread() }, kept)
        }
    };
    drop(turn);
    Ok(Json(WrittenBody {
        version: PageVersion::of(page_id, at),
        undo_version_id,
    }))
}

/// These blocks, whatever was there.
#[derive(Debug)]
struct WholePage(Vec<Block>);

impl Change for WholePage {
    type Note = ();

    fn takes(&self, _: Size) -> usize {
        Work::Blocks.takes(Size::of_blocks(&self.0))
    }

    async fn make(
        &self,
        _: &Arc<Content>,
        _: &KnownThreads,
        _: &Claim,
    ) -> Result<(Wanted, ()), AppError> {
        let blocks = self.0.clone();
        let new_bytes = held(&blocks);
        Ok((Wanted { blocks, new_bytes }, ()))
    }
}
