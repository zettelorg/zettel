//! What is on a page, as it is stored at this moment.
//!
//! Everybody on an open page sees only what is stored, so this is what they see, and it asks nothing of the
//! page's room: whoever reads a page again and again must not slow down those who type on it.

use zettel_api::{ApiErrorCode, Block, BodyPoint, UserId};
use zettel_collab::{Position, StoredUpdate};
use zettel_db::body::{BodyRef, DamagedBody, Opened, ReadBody};
use zettel_db::{PageAccess, Refusal};
use zettel_doc::blocks;
use zettel_doc::engine::{DocEngine as _, LoadError, Stored, Tree, weigh_stored};

use super::memory::{Claim, Size, Work, check_new};
use crate::app_error::AppError;
use crate::collab::{damage_of, load, stored_bytes};
use crate::{AppState, Lane};

pub(super) const PAGE_DAMAGED: Refusal = Refusal::new(
    ApiErrorCode::PageDamaged,
    "the content of this page cannot be read any more, and has to be recovered",
);

/// The content of a page.
#[derive(Debug)]
pub(super) struct Content {
    pub(super) at: BodyPoint,
    pub(super) blocks: Vec<Block>,
}

/// What there is of a page.
#[derive(Debug)]
pub(super) enum Found<T> {
    Whole(T),
    Damaged(DamagedBody),
}

/// The content of a page for its reader. Whoever goes on to make something of it keeps the claim until that is
/// done.
pub(super) async fn read(
    state: &AppState,
    page: &PageAccess,
) -> Result<(Content, Claim), AppError> {
    read_to_change(state, page, 0).await
}

/// The same for whoever needs so much memory more, for what is to become of the page.
pub(super) async fn read_to_change(
    state: &AppState,
    page: &PageAccess,
    more: usize,
) -> Result<(Content, Claim), AppError> {
    check_new(more)?;
    let whose = (page.scope().user_id(), page.body());
    match look_and_claim(state, whose, more).await? {
        Found::Whole(content) => Ok(content),
        Found::Damaged(_) => Err(PAGE_DAMAGED.into()),
    }
}

/// The same for whoever wants to know what is wrong with it.
pub(super) async fn look(state: &AppState, page: &PageAccess) -> Result<Found<Content>, AppError> {
    let whose = (page.scope().user_id(), page.body());
    Ok(match look_and_claim(state, whose, 0).await? {
        Found::Whole((content, _)) => Found::Whole(content),
        Found::Damaged(damaged) => Found::Damaged(damaged),
    })
}

/// Mostly the blocks are stored as well. While people type, and some seconds after that, the document is newer.
async fn look_and_claim(
    state: &AppState,
    (account, body): (UserId, BodyRef),
    more: usize,
) -> Result<Found<(Content, Claim)>, AppError> {
    if let Some(stored) = state.db().projected_body(&body).await? {
        let takes = Work::Blocks.takes(Size::of_json(stored.json())) + more;
        let claim = state.content_memory().claim(account, takes).await?;
        let at = stored.at;
        let blocks = stored.blocks().await?;
        return Ok(Found::Whole((Content { at, blocks }, claim)));
    }
    let takes = |size| Work::Document.takes(size) + more;
    let found = document(state, (account, body), takes, |tree| blocks::read(&tree)).await?;
    Ok(match found {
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
/// size. If it is a damaged one that nobody has marked, this does not either.
pub(super) async fn document<T: Send + 'static>(
    state: &AppState,
    (account, body): (UserId, BodyRef),
    takes: impl Fn(Size) -> usize,
    make: impl FnOnce(Tree) -> T + Send + 'static,
) -> Result<Found<Made<T>>, AppError> {
    let claimed = open(state, (account, body), takes).await?;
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

/// What a page takes turns out only when it is read. What was read goes away while a large one waits, and is read
/// again then.
async fn open(
    state: &AppState,
    (account, body): (UserId, BodyRef),
    takes: impl Fn(Size) -> usize,
) -> Result<Found<(ReadBody, Claim)>, AppError> {
    let mut claim: Option<Claim> = None;
    loop {
        let stored = match state.db().read_body(&body).await? {
            Opened::Body(stored) => stored,
            Opened::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
            Opened::Gone => return Err(Refusal::NO_PAGE.into()),
        };
        let (stored, size) = weigh(state, stored).await?;
        let bytes = takes(size);
        if let Some(claim) = claim.take_if(|claim| claim.covers(bytes)) {
            return Ok(Found::Whole((stored, claim)));
        }
        drop((stored, claim.take()));
        claim = Some(state.content_memory().claim(account, bytes).await?);
    }
}

/// Up to so many stored bytes it takes less than a millisecond.
const QUICK: usize = 256 << 10;

/// What the document takes when it is loaded.
async fn weigh(state: &AppState, stored: ReadBody) -> Result<(ReadBody, Size), AppError> {
    let bytes = stored_bytes(&stored.content);
    let look = move || {
        let content = &stored.content;
        let weight = weigh_stored(&Stored {
            snapshot: content.snapshot.as_deref(),
            log: content.log.iter().map(StoredUpdate::as_bytes).collect(),
        });
        // Bytes that are no document are turned away when they are loaded.
        let weight = weight.unwrap_or(bytes);
        (stored, Size { weight, bytes })
    };
    if bytes <= QUICK {
        return Ok(look());
    }
    Ok(state.cpu().run(Lane::Interactive, look).await?)
}
