//! Pages that are made with a text.

use anyhow::Context as _;
use zettel_api::{AndFiles, Block, CreatedPage, PageDraft, PageTitle};
use zettel_db::body::{FirstBody, NewBody, PageContent};
use zettel_db::files::WaitsForPage;
use zettel_db::tree::{FirstText, MadePage};
use zettel_db::{DbError, Scope};
use zettel_doc::blocks::{KnownThreads, read, seed};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use zettel_doc::markdown::{Parsed, Reading};
use zettel_doc::schema::engine_config;
use zettel_doc::words::without_title;

use super::markdown::parsed;
use super::memory::{Size, Work, check_page, claim, most_of_page, whose};
use super::refused::cannot_write;
use super::with_files::{Ready, lines, ready_to_make};
use super::writing::check_replacement;
use crate::app_error::AppError;
use crate::{AppState, Lane};

/// Makes a page, and stores its text and the files that came with it in the same transaction. The files come and the text is
/// read before that begins, because everybody in the workspace waits for it.
pub(crate) async fn create(
    state: &AppState,
    scope: &Scope,
    AndFiles {
        change: mut new,
        files,
    }: AndFiles<PageDraft>,
) -> Result<CreatedPage, AppError> {
    let db = state.db();
    let markdown = new.markdown.take();
    if markdown.is_none() && files.is_empty() {
        let MadePage { page, tags } = db.create_page_with(scope, &new, None).await?;
        return Ok(CreatedPage::new(page, None, tags, Vec::new()));
    }
    db.may_create_in(scope, new.place).await?;
    let writer = state.collab().store().and_then(|store| store.writer());
    let writer = writer.ok_or_else(cannot_write)?;
    let is_said = markdown.is_some();
    // From here on the page has a text, which the transaction holds it to.
    new.markdown = Some(String::new());
    let text = AndFiles {
        change: markdown.unwrap_or_default(),
        files,
    };
    let (markdown, Ready { others, files }) = ready_to_make(state, scope, text).await?;
    let (first, lost) = first_text(state, scope, (&new.title, markdown, others)).await?;
    let spent = state.collab().spend(scope.user_id(), first.bytes());
    spent.map_err(|wait| AppError::RateLimited { wait })?;
    let lines = lines(&files.files());
    let files = files.for_good();
    let files: Vec<&WaitsForPage> = files.iter().map(AsRef::as_ref).collect();
    let text = FirstText {
        writer,
        body: &first,
        files: &files,
    };
    let made = db.create_page_with(scope, &new, Some(text)).await;
    // A page that was not made costs nothing.
    if made.as_ref().is_err_and(is_certain) {
        state.collab().give_back(scope.user_id(), first.bytes());
    }
    let lost = is_said.then(|| lost.into_iter().collect());
    let MadePage { page, tags } = made?;
    Ok(CreatedPage::new(page, lost, tags, lines))
}

/// What a page with this `title` and this text begins with, and `others` after it.
async fn first_text(
    state: &AppState,
    scope: &Scope,
    (title, markdown, others): (&PageTitle, String, Vec<Block>),
) -> Result<(FirstBody, Losses), AppError> {
    let Parsed { blocks, lost, .. } = parsed(state, scope, markdown, Reading::Page).await?;
    // Programs like to write the title there too, and it would be on the page twice.
    let mut blocks = without_title(blocks, title);
    blocks.extend(others);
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
    Ok((first.await??, lost))
}

/// Whether nothing was stored for sure.
fn is_certain(error: &DbError) -> bool {
    match error {
        DbError::OutcomeUnknown(_) => false,
        DbError::Unavailable(_)
        | DbError::Constraint { .. }
        | DbError::Refused(_)
        | DbError::RefusedNamed { .. }
        | DbError::Internal(_) => true,
    }
}

/// The first document of a page. It is read again, as whoever opens the page first will do: so a page that
/// could not be opened is found here, and what search gets is what the document says.
pub(crate) fn first_document(blocks: &[Block]) -> anyhow::Result<NewBody> {
    let snapshot = seed(blocks)?;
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
