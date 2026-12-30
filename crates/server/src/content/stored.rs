//! What is on a page, as it is stored at this moment.
//!
//! Everybody on an open page sees only what is stored, so this is what they see, and it asks nothing of the
//! page's room: whoever reads a page again and again must not slow down those who type on it.

use zettel_api::{ApiErrorCode, Block, BodyPoint};
use zettel_collab::Position;
use zettel_db::body::{BodyRef, DamagedBody, Opened, ReadBody};
use zettel_db::{PageAccess, Refusal};
use zettel_doc::blocks;
use zettel_doc::engine::{DocEngine as _, LoadError, Tree};

use super::memory::{Claim, Size, Whose, Work, check_new, claim, for_export, whose};
use crate::app_error::AppError;
use crate::collab::{damage_of, load, stored_bytes, weigh, weigh_stored};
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
    let (mut content, claim) = read_to_change(state, page, |_| 0).await?;
    if !page.scope().names_people() {
        blocks::without_people(&mut content.blocks);
    }
    Ok((content, claim))
}

/// The same for whoever needs so much memory more for what is to become of a page of this size. If that is more than
/// there is, it is refused: at once if the page has nothing to do with it.
pub(super) async fn read_to_change(
    state: &AppState,
    page: &PageAccess,
    more: impl Fn(Size) -> usize,
) -> Result<(Content, Claim), AppError> {
    let more = |size| {
        let more = more(size);
        check_new(state, more).map(|()| more)
    };
    more(Size::default())?;
    let whose = (whose(page.scope()), page.body());
    match look_and_claim(state, whose, more).await? {
        Found::Whole(content) => Ok(content),
        Found::Damaged(_) => Err(PAGE_DAMAGED.into()),
    }
}

/// The same for whoever wants to know what is wrong with it.
pub(super) async fn look(state: &AppState, page: &PageAccess) -> Result<Found<Content>, AppError> {
    let whose = (whose(page.scope()), page.body());
    Ok(match look_and_claim(state, whose, |_| Ok(0)).await? {
        Found::Whole((content, _)) => Found::Whole(content),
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
    look_and_claim(state, whose, |size| Ok(for_export(size))).await
}

/// Mostly the blocks are stored as well. While people type, and some seconds after that, the document is newer.
/// `more` is what the caller makes of a page of this size, beside reading it.
async fn look_and_claim(
    state: &AppState,
    (whose, body): (Whose, BodyRef),
    more: impl Fn(Size) -> Result<usize, AppError>,
) -> Result<Found<(Content, Claim)>, AppError> {
    if let Some(stored) = state.db().projected_body(&body).await? {
        let size = Size::of_json(stored.json());
        let takes = Work::Blocks.takes(size) + more(size)?;
        let claim = claim(state, whose, takes).await?;
        let at = stored.at;
        let blocks = stored.blocks().await?;
        return Ok(Found::Whole((Content { at, blocks }, claim)));
    }
    let takes = |size| Ok(Work::Document.takes(size) + more(size)?);
    let found = document(state, (whose, body), takes, |tree| blocks::read(&tree)).await?;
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
/// size, or is refused for it. If it is a damaged one that nobody has marked, this does not either.
pub(super) async fn document<T: Send + 'static>(
    state: &AppState,
    (whose, body): (Whose, BodyRef),
    takes: impl Fn(Size) -> Result<usize, AppError>,
    make: impl FnOnce(Tree) -> T + Send + 'static,
) -> Result<Found<Made<T>>, AppError> {
    let claimed = open(state, (whose, body), takes).await?;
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
    (whose, body): (Whose, BodyRef),
    takes: impl Fn(Size) -> Result<usize, AppError>,
) -> Result<Found<(ReadBody, Claim)>, AppError> {
    let mut claimed: Option<Claim> = None;
    loop {
        let stored = match state.db().read_body(&body).await? {
            Opened::Body(stored) => stored,
            Opened::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
            Opened::Gone => return Err(Refusal::NO_PAGE.into()),
        };
        let (stored, size) = size(state, stored).await?;
        let bytes = takes(size)?;
        if let Some(claim) = claimed.take_if(|claim| claim.covers(bytes)) {
            return Ok(Found::Whole((stored, claim)));
        }
        drop((stored, claimed.take()));
        claimed = Some(claim(state, whose, bytes).await?);
    }
}

/// What the document takes when it is loaded.
async fn size(state: &AppState, stored: ReadBody) -> Result<(ReadBody, Size), AppError> {
    let bytes = stored_bytes(&stored.content);
    let of = |stored: &ReadBody| weigh_stored(&stored.content);
    let (stored, weight) = weigh(state.cpu(), Lane::Interactive, stored, bytes, of).await?;
    Ok((stored, Size { weight, bytes }))
}
