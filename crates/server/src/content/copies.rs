//! Copies of pages, with what is on them.
//!
//! What is on the pages is read, and the copies of it are made, before the transaction begins that everybody
//! in the workspace waits for. If other pages are there by then, all of it is done again.

use std::collections::BTreeMap;

use futures_util::stream::{self, StreamExt as _, TryStreamExt as _};
use zettel_api::{DuplicatedPage, PageId, SubpageCopy};
use zettel_collab::fresh_document;
use zettel_db::body::{BodyRef, FirstBody, PageContent};
use zettel_db::tree::{CopiedFile, CopiedText, CopyPlan};
use zettel_db::{Refusal, Scope};
use zettel_doc::blocks::{Copies, copy_of, links, read};
use zettel_doc::engine::{ClientId, OctoEngine, Tree};
use zettel_doc::schema::engine_config;

use super::refused::cannot_write;
use super::stored::{self, Found, PAGE_DAMAGED};
use crate::app_error::AppError;
use crate::{AppState, Lane};

/// How often a copy is planned while others add and remove pages below it.
const TRIES: usize = 3;

/// How many pages are read at the same time.
const AT_ONCE: usize = 4;

pub(crate) async fn duplicate(
    state: &AppState,
    scope: &Scope,
    page: PageId,
    subpages: SubpageCopy,
) -> Result<DuplicatedPage, AppError> {
    let db = state.db();
    let writer = state.collab().store().and_then(|store| store.writer());
    for _ in 0..TRIES {
        let plan = db.plan_copy(scope, page, subpages).await?;
        let has_text = plan.sources().iter().any(|source| source.body().is_some());
        if has_text && writer.is_none() {
            return Err(cannot_write());
        }
        let text = text_of(state, scope, &plan).await?;
        if let Some(copied) = db.duplicate_page(scope, &plan, writer, &text).await? {
            return Ok(copied);
        }
    }
    Err(Refusal::SOURCES_CHANGE.into())
}

/// Everything that goes on the copies.
async fn text_of(state: &AppState, scope: &Scope, plan: &CopyPlan) -> Result<CopiedText, AppError> {
    let mut sources: Vec<(PageId, BodyRef)> = Vec::new();
    for source in plan.sources() {
        sources.extend(source.body().map(|body| (source.page(), body)));
    }
    let pages = plan.pages();
    let copied = stream::iter(sources)
        .map(|source| copy_text(state, scope, (plan, &pages), source))
        .buffer_unordered(AT_ONCE)
        .try_collect::<Vec<_>>();
    let mut text = CopiedText::default();
    for (page, body, files) in copied.await? {
        text.bodies.insert(page, body);
        text.files.extend(files);
    }
    Ok(text)
}

async fn copy_text(
    state: &AppState,
    scope: &Scope,
    (plan, pages): (&CopyPlan, &BTreeMap<PageId, PageId>),
    (page, body): (PageId, BodyRef),
) -> Result<(PageId, FirstBody, Vec<CopiedFile>), AppError> {
    let read = stored::document(state, body, |tree| {
        let named = links(&read(&tree)).files;
        (tree, named)
    });
    let Found::Whole(original) = read.await? else {
        // Nobody has found out before.
        return Err(PAGE_DAMAGED.into());
    };
    let (tree, named) = original.made;
    let named: Vec<_> = named.into_iter().map(|file| (page, file)).collect();
    let files = state.db().files_to_copy(scope, plan, &named).await?;
    let copies = Copies {
        pages: pages.clone(),
        files: files.iter().map(|it| (it.file(), it.copy())).collect(),
    };
    let made = state
        .cpu()
        .run(Lane::Interactive, move || first_body(&tree, &copies));
    let made = made.await??;
    drop(original.turn);
    Ok((page, made, files))
}

/// The document of a copy, which has a history of its own.
fn first_body(original: &Tree, copies: &Copies) -> Result<FirstBody, AppError> {
    let copy = copy_of(original, copies);
    let snapshot = fresh_document::<OctoEngine>(&copy, ClientId::random(), engine_config());
    let snapshot = snapshot.map_err(|error| AppError::Internal(error.into()))?;
    Ok(FirstBody::new(snapshot, &PageContent::new(read(&copy)))?)
}
