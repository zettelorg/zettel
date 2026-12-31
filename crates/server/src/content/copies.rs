//! Copies of pages, with what is on them.
//!
//! What is on the pages is read, and the copies of it are made, before the transaction begins that everybody
//! in the workspace waits for. If other pages are there by then, all of it is done again.

use std::collections::BTreeMap;
use std::time::Duration;

use tokio::time::{Instant, timeout_at};
use zettel_api::{ApiErrorCode, DuplicatedPage, PageId, SubpageCopy};
use zettel_collab::fresh_document;
use zettel_db::body::{BodyRef, FirstBody, PageContent};
use zettel_db::tree::{CopiedFile, CopiedText, CopyPlan};
use zettel_db::{Refusal, Scope};
use zettel_doc::blocks::{Copies, copy_of, links, read};
use zettel_doc::engine::{ClientId, OctoEngine, Tree};
use zettel_doc::schema::engine_config;

use super::memory::{PATIENCE, Work, copying, most_of_copies, whose};
use super::refused::cannot_write;
use super::stored::{self, Found, PAGE_DAMAGED};
use crate::app_error::AppError;
use crate::http::TIME_LIMIT;
use crate::{AppState, Lane};

/// How often a copy is planned while others add and remove pages below it.
const TRIES: usize = 3;

/// So long the copies may take, so that they can still be stored before the request is given up.
const PREPARATION: Duration = Duration::from_secs(15);

const _: () = assert!(PATIENCE.as_secs() + PREPARATION.as_secs() < TIME_LIMIT.as_secs());

/// What is stored for a page or a file beside its content.
const ROW: usize = 1 << 10;

const TOO_MUCH_AT_ONCE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this is too much to be copied at once: copy a part of it",
);

pub(crate) async fn duplicate(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    subpages: SubpageCopy,
) -> Result<DuplicatedPage, AppError> {
    let db = state.db();
    let writer = state.collab().store().and_then(|store| store.writer());
    let _turn = copying(state, scope.user_id()).await?;
    let until = Instant::now() + PREPARATION;
    let mut spent = 0;
    for _ in 0..TRIES {
        let plan = db.plan_copy(scope, page, subpages).await?;
        let has_text = plan.sources().iter().any(|source| source.body().is_some());
        if has_text && writer.is_none() {
            return Err(cannot_write());
        }
        let text = timeout_at(until, text_of(state, scope, &plan)).await;
        let text = text.map_err(|_elapsed| TOO_MUCH_AT_ONCE)??;
        let bytes = text.bodies.values().map(FirstBody::bytes).sum::<usize>()
            + (plan.sources().len() + text.files.len()) * ROW;
        // What was paid for a plan that has failed does for the next one.
        let more = state
            .collab()
            .spend(scope.user_id(), bytes.saturating_sub(spent));
        more.map_err(|wait| AppError::RateLimited { wait })?;
        spent = bytes.max(spent);
        if let Some(copied) = db.duplicate_page(scope, &plan, writer, &text).await? {
            return Ok(copied);
        }
    }
    Err(Refusal::SOURCES_CHANGE.into())
}

/// Everything that goes on the copies. One page after the other, and of each only what is stored stays in memory.
async fn text_of(state: &AppState, scope: &Scope, plan: &CopyPlan) -> Result<CopiedText, AppError> {
    let pages = plan.pages();
    let mut text = CopiedText::default();
    let (mut bytes, most) = (0, most_of_copies(state));
    for source in plan.sources() {
        let Some(body) = source.body() else {
            continue;
        };
        let whose = (scope, source.page(), body);
        let (first, files) = copy_text(state, (plan, &pages), whose).await?;
        bytes += first.bytes();
        if bytes > most {
            return Err(TOO_MUCH_AT_ONCE.into());
        }
        text.bodies.insert(source.page(), first);
        text.files.extend(files);
    }
    Ok(text)
}

async fn copy_text(
    state: &AppState,
    (plan, pages): (&CopyPlan, &BTreeMap<PageId, PageId>),
    (scope, page, body): (&Scope, PageId, BodyRef),
) -> Result<(FirstBody, Vec<CopiedFile>), AppError> {
    let whose = (whose(scope), body);
    let takes = |size| Work::Copy.takes(size);
    let read = stored::document(state, whose, None, takes, |tree| {
        let named = links(&read(&tree)).files;
        (tree, named)
    });
    let original = match read.await? {
        Found::Whole(original) => original,
        Found::Damaged(damaged) => {
            // Nobody has found out before. Now it can be recovered.
            if let Some(store) = state.collab().store() {
                store.mark_damaged(body, damaged).await?;
            }
            return Err(PAGE_DAMAGED.into());
        }
    };
    let (tree, named) = original.made;
    let named: Vec<_> = named.into_iter().map(|file| (page, file)).collect();
    let files = state.db().files_to_copy(scope, plan, &named).await?;
    let copies = Copies {
        pages: pages.clone(),
        files: files.iter().map(|it| (it.file(), it.copy())).collect(),
    };
    let claim = original.claim;
    let made = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        first_body(tree, &copies)
    });
    Ok((made.await??, files))
}

/// The document of a copy, which has a history of its own.
fn first_body(original: Tree, copies: &Copies) -> Result<FirstBody, AppError> {
    let copy = copy_of(&original, copies);
    drop(original);
    let snapshot = fresh_document::<OctoEngine>(&copy, ClientId::random(), engine_config());
    let snapshot = snapshot.map_err(|error| AppError::Internal(error.into()))?;
    Ok(FirstBody::new(snapshot, &PageContent::new(read(&copy)))?)
}

#[cfg(test)]
#[path = "copies_tests.rs"]
mod tests;
