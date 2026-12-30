//! Pages that are made with a text.

use anyhow::Context as _;
use zettel_api::{Block, CreatedPage, PageDraft};
use zettel_db::body::{FirstBody, NewBody, PageContent};
use zettel_db::{DbError, MadePage, Scope};
use zettel_doc::blocks::{KnownThreads, read, seed};
use zettel_doc::engine::{ClientId, DocEngine as _, OctoEngine, Stored};
use zettel_doc::markdown::{Losses, Parsed};
use zettel_doc::schema::engine_config;

use super::markdown::parsed;
use super::memory::{Size, Work, check_page, claim, most_of_page, whose};
use super::refused::cannot_write;
use super::writing::check_replacement;
use crate::app_error::AppError;
use crate::pages::PageAddresses;
use crate::{AppState, Lane};

/// Makes a page, and stores its text in the same transaction. The text is read before that begins, because everybody
/// in the workspace waits for it.
pub(crate) async fn create(
    state: &AppState,
    scope: &Scope,
    mut new: PageDraft,
) -> Result<CreatedPage, AppError> {
    let db = state.db();
    let Some(markdown) = new.markdown.as_mut().map(std::mem::take) else {
        let made = db.create_page(scope, &new).await?;
        return Ok(created((state, scope), made, None));
    };
    db.may_create_in(scope, new.place).await?;
    let writer = state.collab().store().and_then(|store| store.writer());
    let writer = writer.ok_or_else(cannot_write)?;
    let Parsed { blocks, lost } = parsed(state, scope, markdown).await?;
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
    let first = first.await??;
    let spent = state.collab().spend(scope.user_id(), first.bytes());
    spent.map_err(|wait| AppError::RateLimited { wait })?;
    let made = db.create_page_with(scope, &new, (writer, &first)).await;
    // A page that was not made costs nothing.
    if made.as_ref().is_err_and(is_certain) {
        state.collab().give_back(scope.user_id(), first.bytes());
    }
    Ok(created((state, scope), made?, Some(lost)))
}

/// The answer, from what was read before the page was stored for good.
fn created(
    (state, scope): (&AppState, &Scope),
    made: MadePage,
    lost: Option<Losses>,
) -> CreatedPage {
    let MadePage { page, way } = made;
    let url = PageAddresses::told_to(scope, state).of(&way.workspace, page.node.id);
    let lost = lost.map(|lost| lost.into_iter().collect());
    CreatedPage::new(page, (way.path, url), lost)
}

/// Whether nothing was stored for sure.
fn is_certain(error: &DbError) -> bool {
    match error {
        DbError::OutcomeUnknown(_) => false,
        DbError::Unavailable(_)
        | DbError::Constraint { .. }
        | DbError::Refused(_)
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
