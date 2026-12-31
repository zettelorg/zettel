//! Pages that are made with a text.

use anyhow::Context as _;
use zettel_api::{AndFiles, Block, CreatedPage, NewFile, PageAndText, PageTitle};
use zettel_db::body::{FirstBody, NewBody, PageContent};
use zettel_db::tree::{FirstText, MadePage};
use zettel_db::{DbError, Scope};
use zettel_doc::blocks::{KnownThreads, read, seed, seed_with_threads};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Snapshot, Stored};
use zettel_doc::markdown::{Losses, Parsed, Reading};
use zettel_doc::schema::engine_config;
use zettel_doc::words::without_title;

use super::markdown::parsed;
use super::memory::{Size, Work, check_page, claim, most_of_page, whose};
use super::refused::cannot_write;
use super::with_files::{Ready, lines, prepared, ready_to_make};
use super::writing::check_replacement;
use crate::app_error::AppError;
use crate::http::AnswerBy;
use crate::{AppState, Lane};

/// Makes a page, and stores its text and the files that came with it in the same transaction. The files come and the text is
/// read before that begins, because everybody in the workspace waits for it.
pub(crate) async fn create(
    state: &AppState,
    scope: &Scope,
    AndFiles { change, files }: AndFiles<PageAndText>,
    by: AnswerBy,
) -> Result<CreatedPage, AppError> {
    let db = state.db();
    let PageAndText {
        page: new,
        markdown,
    } = change;
    if markdown.is_none() && files.is_empty() {
        let MadePage { page, tags } = db.create_page_with(scope, &new, None).await?;
        return Ok(CreatedPage::new(page, None, tags, Vec::new()));
    }
    db.may_create_in(scope, new.place).await?;
    let writer = state.collab().store().and_then(|store| store.writer());
    let writer = writer.ok_or_else(cannot_write)?;
    let is_said = markdown.is_some();
    let first = first_text(state, scope, (&new.title, markdown, files), by);
    let (body, lost, Ready { files, ahead, .. }) = prepared(by, first).await?;
    let spent = state.collab().spend(scope.user_id(), body.bytes());
    spent.map_err(|wait| AppError::RateLimited { wait })?;
    let waits = ahead.waits();
    let text = FirstText {
        writer,
        body: &body,
        files: &waits.iter().map(AsRef::as_ref).collect::<Vec<_>>(),
    };
    let making = Box::pin(db.create_page_with(scope, &new, Some(text)));
    let made = ahead.stored_by(making).await;
    // A page that was not made costs nothing.
    if made.as_ref().is_err_and(DbError::has_stored_nothing) {
        state.collab().give_back(scope.user_id(), body.bytes());
    }
    let MadePage { page, tags } = made?;
    let lost = is_said.then(|| lost.into_iter().collect());
    Ok(CreatedPage::new(page, lost, tags, lines(&files)))
}

/// What a page with this `title` begins with: the text, and the files that it does not show after it.
async fn first_text(
    state: &AppState,
    scope: &Scope,
    (title, markdown, files): (&PageTitle, Option<String>, Vec<NewFile>),
    by: AnswerBy,
) -> Result<(FirstBody, Losses, Ready), AppError> {
    let mut markdown = markdown.unwrap_or_default();
    let mut ready = ready_to_make(state, scope, (&mut markdown, files), by).await?;
    let Parsed { blocks, lost, .. } = parsed(state, scope, markdown, Reading::Page).await?;
    // Programs like to write the title there too, and it would be on the page twice.
    let mut blocks = without_title(blocks, title);
    blocks.append(&mut ready.others);
    // What the room of a page would refuse. Nobody has said anything about a page that is not there yet.
    check_page(most_of_page(state), &blocks, 0)?;
    check_replacement(&[], &blocks, &KnownThreads::default())?;
    let takes = Work::Anew.takes(Size::of_blocks(&blocks));
    let claim = claim(state, whose(scope), takes).await?;
    let first = state.cpu().run(Lane::Interactive, move || {
        let _claim = claim;
        let body = first_document(&blocks).map_err(AppError::Internal)?;
        Ok::<_, AppError>(FirstBody::new(body.snapshot, &body.content)?)
    });
    Ok((first.await??, lost, ready))
}

/// The first document of a page. It is read again, as whoever opens the page first will do: so a page that
/// could not be opened is found here, and what search gets is what the document says.
pub(crate) fn first_document(blocks: &[Block]) -> anyhow::Result<NewBody> {
    opened(seed(blocks)?)
}

/// The same for a page that is stored together with threads about its words, which have their marks in `blocks`.
pub(crate) fn first_document_with_threads(blocks: &[Block]) -> anyhow::Result<NewBody> {
    opened(seed_with_threads(blocks)?)
}

fn opened(snapshot: Snapshot) -> anyhow::Result<NewBody> {
    let stored = Stored {
        snapshot: Some(snapshot.as_bytes()),
        log: Vec::new(),
    };
    let document = OctoEngine::load(ClientId::random(), &stored, engine_config())
        .context("a new page cannot be opened")?;
    Ok(NewBody {
        content: PageContent::new(read(&document.tree()?)),
        snapshot,
    })
}

#[cfg(test)]
#[path = "first_tests.rs"]
mod tests;
