//! What is on a page, as it is stored at this moment.
//!
//! Everybody on an open page sees only what is stored, so this is what they see, and it asks nothing of the
//! page's room: whoever reads a page again and again must not slow down those who type on it.

use zettel_api::{ApiErrorCode, Block, BodyPoint};
use zettel_collab::Position;
use zettel_db::body::{BodyRef, DamagedBody, ReadBody};
use zettel_db::{PageAccess, Refusal};
use zettel_doc::blocks;
use zettel_doc::engine::{DocEngine as _, LoadError, Tree};

use super::memory::{
    Claim, Size, Whose, Work, before_reading, check_new, claim, for_export, whose,
};
use super::share::{self, Enough};
use crate::app_error::AppError;
use crate::collab::{damage_of, load};
use crate::{AppState, Lane};

pub(super) const PAGE_DAMAGED: Refusal = Refusal::new(
    ApiErrorCode::PageDamaged,
    "the content of this page cannot be read any more, and has to be recovered",
);

/// The content of a page.
#[derive(Debug)]
pub(crate) struct Content {
    pub(crate) at: BodyPoint,
    pub(crate) blocks: Vec<Block>,
}

/// What there is of a page.
#[derive(Debug)]
pub(crate) enum Found<T> {
    Whole(T),
    Damaged(DamagedBody),
}

/// The content of a page for its reader. Whoever goes on to make something of it keeps the claim until that is
/// done. A reader who is told of nobody gets a word where somebody is mentioned, in whatever shape the content
/// is answered.
pub(super) async fn read(
    state: &AppState,
    page: &PageAccess,
) -> Result<(Content, Claim), AppError> {
    let (mut content, claim) = read_to_change(state, page, 0).await?;
    if !page.scope().names_people() {
        blocks::without_people(&mut content.blocks);
    }
    Ok((content, claim))
}

/// The same for whoever needs so much memory more, for what is to become of the page.
pub(super) async fn read_to_change(
    state: &AppState,
    page: &PageAccess,
    more: usize,
) -> Result<(Content, Claim), AppError> {
    check_new(state, more)?;
    let whose = (whose(page.scope()), page.body());
    match look_and_claim(state, whose, |_| more).await? {
        Found::Whole(content) => Ok(content),
        Found::Damaged(_) => Err(PAGE_DAMAGED.into()),
    }
}

/// The same for somebody who has memory and may wait for none, because others wait for them.
pub(super) async fn read_with(
    state: &AppState,
    page: &PageAccess,
    (share, more): (&Claim, usize),
) -> Result<Enough<Content>, AppError> {
    match look_with(state, page.body(), share, |_| more).await? {
        Found::Whole(content) => Ok(content),
        Found::Damaged(_) => Err(PAGE_DAMAGED.into()),
    }
}

/// Whether it can be read, for whoever wants to know what is wrong with it. They get nothing of the text, which goes with
/// its claim.
pub(super) async fn look(state: &AppState, page: &PageAccess) -> Result<Found<()>, AppError> {
    let whose = (whose(page.scope()), page.body());
    Ok(match look_and_claim(state, whose, |_| 0).await? {
        Found::Whole(_) => Found::Whole(()),
        Found::Damaged(damaged) => Found::Damaged(damaged),
    })
}

/// The same for an export, which goes on without a page that is damaged, and makes more of one that is not: the
/// claim is for all of that, until the last byte of it is given out.
pub(crate) async fn read_for_export(
    state: &AppState,
    page: &PageAccess,
) -> Result<Found<(Content, Claim)>, AppError> {
    let whose = (whose(page.scope()), page.body());
    look_and_claim(state, whose, for_export).await
}

/// Waits until there is memory for the page. `more` is what the caller makes of a page of this size, beside reading it.
async fn look_and_claim(
    state: &AppState,
    (whose, body): (Whose, BodyRef),
    more: impl Fn(Size) -> usize,
) -> Result<Found<(Content, Claim)>, AppError> {
    let mut wanted = before_reading(None, |size| Work::Blocks.takes(size) + more(size));
    loop {
        // What was read has gone, and so has the claim: nobody waits for one with another one in hand.
        let share = claim(state, whose, wanted).await?;
        match look_with(state, body, &share, &more).await? {
            Found::Whole(Enough::There(content)) => return Ok(Found::Whole((content, share))),
            Found::Whole(Enough::Needs(more)) => wanted = more,
            Found::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
        }
    }
}

/// Mostly the blocks are stored as well. While people type, and some seconds after that, the document is newer.
async fn look_with(
    state: &AppState,
    body: BodyRef,
    share: &Claim,
    more: impl Fn(Size) -> usize,
) -> Result<Found<Enough<Content>>, AppError> {
    let takes = |size| Work::Blocks.takes(size) + more(size);
    match share::projected(state, &body, share, takes).await? {
        Some(Enough::There(stored)) => {
            let at = stored.at;
            let blocks = stored.blocks().await?;
            return Ok(Found::Whole(Enough::There(Content { at, blocks })));
        }
        Some(Enough::Needs(bytes)) => return Ok(Found::Whole(Enough::Needs(bytes))),
        None => {}
    }
    let takes = |size| Work::Document.takes(size) + more(size);
    let read = match share::document(state, &body, share, takes).await? {
        Found::Whole(Enough::There(read)) => read,
        Found::Whole(Enough::Needs(bytes)) => return Ok(Found::Whole(Enough::Needs(bytes))),
        Found::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
    };
    let made = made(state, body, (read, share.clone()), |tree| {
        blocks::read(&tree)
    });
    Ok(match made.await? {
        Found::Whole(Made { at, made, .. }) => {
            let blocks = made;
            Found::Whole(Enough::There(Content { at, blocks }))
        }
        Found::Damaged(damaged) => Found::Damaged(damaged),
    })
}

/// What was made from a document.
#[derive(Debug)]
pub(super) struct Made<T> {
    pub(super) at: BodyPoint,
    pub(super) made: T,
    /// Keep it as long as something of the size of the document is kept.
    pub(super) claim: Claim,
}

/// Makes something from the document of a page, which `takes` so much memory in all if the document has this
/// size, and waits for that. If it is a damaged one that nobody has marked, this does not either.
pub(super) async fn document<T: Send + 'static>(
    state: &AppState,
    (whose, body): (Whose, BodyRef),
    takes: impl Fn(Size) -> usize,
    make: impl FnOnce(Tree) -> T + Send + 'static,
) -> Result<Found<Made<T>>, AppError> {
    let mut wanted = before_reading(None, &takes);
    let read = loop {
        let share = claim(state, whose, wanted).await?;
        match share::document(state, &body, &share, &takes).await? {
            Found::Whole(Enough::There(read)) => break (read, share),
            Found::Whole(Enough::Needs(bytes)) => wanted = bytes,
            Found::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
        }
    };
    made(state, body, read, make).await
}

async fn made<T: Send + 'static>(
    state: &AppState,
    body: BodyRef,
    (read, claim): (ReadBody, Claim),
    make: impl FnOnce(Tree) -> T + Send + 'static,
) -> Result<Found<Made<T>>, AppError> {
    let ReadBody {
        body: id,
        content,
        last,
    } = read;
    let made = state.cpu().run(Lane::Interactive, move || {
        let tree = load(&content)?.tree()?;
        Ok::<_, LoadError>((make(tree), claim))
    });
    match made.await? {
        Ok((made, claim)) => Ok(Found::Whole(Made {
            at: Position::new(id.generation, last).into(),
            made,
            claim,
        })),
        Err(LoadError::Fault(fault)) => Err(AppError::Internal(fault.into())),
        Err(error @ (LoadError::Snapshot(_) | LoadError::LogEntry { .. })) => {
            tracing::error!(%error, page = ?body.page_id().0, "a page cannot be read");
            Ok(Found::Damaged(DamagedBody {
                generation: id.generation,
                damage: damage_of(&error),
            }))
        }
    }
}
