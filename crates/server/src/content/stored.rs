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

use super::memory::{Claim, Size, Whose, Work, check_new, for_export, whose};
use super::share;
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
    read_once_more(state, page, (None, more)).await
}

/// The same for somebody who may have the memory from the last time that they read it.
pub(super) async fn read_once_more(
    state: &AppState,
    page: &PageAccess,
    (have, more): (Option<Claim>, usize),
) -> Result<(Content, Claim), AppError> {
    check_new(state, more)?;
    let whose = (whose(page.scope()), page.body());
    match look_and_claim(state, whose, have, |_| more).await? {
        Found::Whole(content) => Ok(content),
        Found::Damaged(_) => Err(PAGE_DAMAGED.into()),
    }
}

/// Whether it can be read, for whoever wants to know what is wrong with it. They get nothing of the text, which goes with
/// its claim.
pub(super) async fn look(state: &AppState, page: &PageAccess) -> Result<Found<()>, AppError> {
    let whose = (whose(page.scope()), page.body());
    Ok(match look_and_claim(state, whose, None, |_| 0).await? {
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
    look_and_claim(state, whose, None, for_export).await
}

/// Mostly the blocks are stored as well. While people type, and some seconds after that, the document is newer.
/// `more` is what the caller makes of a page of this size, beside reading it. `have` is memory that they have already:
/// nobody waits for a claim with another one in hand.
async fn look_and_claim(
    state: &AppState,
    (whose, body): (Whose, BodyRef),
    have: Option<Claim>,
    more: impl Fn(Size) -> usize,
) -> Result<Found<(Content, Claim)>, AppError> {
    let takes = |size| Work::Blocks.takes(size) + more(size);
    let (projected, claim) = share::projected(state, (whose, &body), have, takes).await?;
    if let Some(stored) = projected {
        let at = stored.at;
        let blocks = stored.blocks().await?;
        return Ok(Found::Whole((Content { at, blocks }, claim)));
    }
    let takes = |size| Work::Document.takes(size) + more(size);
    let made = document(state, (whose, body), Some(claim), takes, |tree| {
        blocks::read(&tree)
    });
    Ok(match made.await? {
        Found::Whole(Made { at, made, claim }) => {
            let blocks = made;
            Found::Whole((Content { at, blocks }, claim))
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
/// size. If it is a damaged one that nobody has marked, this does not either. `have` is memory that the caller has already.
pub(super) async fn document<T: Send + 'static>(
    state: &AppState,
    (whose, body): (Whose, BodyRef),
    have: Option<Claim>,
    takes: impl Fn(Size) -> usize,
    make: impl FnOnce(Tree) -> T + Send + 'static,
) -> Result<Found<Made<T>>, AppError> {
    let claimed = share::document(state, (whose, &body), have, takes).await?;
    let (
        ReadBody {
            body: id,
            content,
            last,
        },
        claim,
    ) = match claimed {
        Found::Whole(claimed) => claimed,
        Found::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
    };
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
