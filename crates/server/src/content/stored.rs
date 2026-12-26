//! What is on a page, as it is stored at this moment.
//!
//! Everybody on an open page sees only what is stored, so this is what they see, and it asks nothing of the
//! page's room: whoever reads a page again and again must not slow down those who type on it.

use tokio::sync::{Semaphore, SemaphorePermit};
use zettel_api::{ApiErrorCode, Block, BodyPoint, PageBody};
use zettel_collab::Position;
use zettel_db::body::{BodyRef, DamagedBody, Opened, ReadBody};
use zettel_db::{PageAccess, Refusal};
use zettel_doc::blocks;
use zettel_doc::engine::{DocEngine as _, LoadError, Tree};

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

/// The content of a page for its reader. Whoever goes on to make something of it keeps the turn until that is
/// done, and not while they wait for something else.
pub(super) async fn read(state: &AppState, page: &PageAccess) -> Result<(Content, Turn), AppError> {
    match look(state, page.body()).await? {
        Found::Whole(content) => Ok(content),
        Found::Damaged(_) => Err(PAGE_DAMAGED.into()),
    }
}

/// The same for whoever wants to know what is wrong with it. Mostly the blocks are stored as well. While people
/// type, and some seconds after that, the document is newer.
pub(super) async fn look(
    state: &AppState,
    body: BodyRef,
) -> Result<Found<(Content, Turn)>, AppError> {
    if let Some(PageBody { version, blocks }) = state.db().projected_body(&body).await? {
        let turn = turn_for(blocks::held(&blocks)).await;
        let at = version;
        return Ok(Found::Whole((Content { at, blocks }, turn)));
    }
    let found = document(state, body, |tree| blocks::read(&tree)).await?;
    Ok(match found {
        Found::Whole(Made { at, made, turn }) => {
            let blocks = made;
            Found::Whole((Content { at, blocks }, turn))
        }
        Found::Damaged(damaged) => Found::Damaged(damaged),
    })
}

/// Past this, a page takes so much memory while something is made of it that only [`LARGE_AT_ONCE`] are.
const LARGE: usize = 4 << 20;

/// So many large pages are worked on at the same time, for everybody together. The rooms and the work in the
/// background have limits of their own.
static LARGE_AT_ONCE: Semaphore = Semaphore::const_new(2);

/// The right to have a large page in memory, or nothing for one that is not.
pub(super) type Turn = Option<SemaphorePermit<'static>>;

/// Waits, if a page of so many bytes has to.
async fn turn_for(bytes: usize) -> Turn {
    if bytes <= LARGE {
        return None;
    }
    // An error would only mean that there is no limit.
    LARGE_AT_ONCE.acquire().await.ok()
}

/// What was made from a document.
#[derive(Debug)]
pub(super) struct Made<T> {
    pub(super) at: BodyPoint,
    pub(super) made: T,
    /// Keep it as long as something of the size of the document is kept.
    pub(super) turn: Turn,
}

/// Makes something from the document of a page. If it is a damaged one that nobody has marked, this does not
/// either.
pub(super) async fn document<T: Send + 'static>(
    state: &AppState,
    body: BodyRef,
    make: impl FnOnce(Tree) -> T + Send + 'static,
) -> Result<Found<Made<T>>, AppError> {
    let (opened, turn) = read_in_turn(state, body).await?;
    let ReadBody {
        body: id,
        content,
        last,
    } = match opened {
        Opened::Body(stored) => stored,
        Opened::Damaged(damaged) => return Ok(Found::Damaged(damaged)),
        Opened::Gone => return Err(Refusal::NO_PAGE.into()),
    };
    let made = state.cpu().run(Lane::Interactive, move || {
        let tree = load(&content)?.tree()?;
        Ok::<_, LoadError>(make(tree))
    });
    match made.await? {
        Ok(made) => Ok(Found::Whole(Made {
            at: Position::new(id.generation, last).into(),
            made,
            turn,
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

/// How large a page is turns out only when it is read. One that has to wait is read again then.
async fn read_in_turn(
    state: &AppState,
    body: BodyRef,
) -> Result<(Opened<ReadBody>, Turn), AppError> {
    let opened = state.db().read_body(&body).await?;
    let bytes = match &opened {
        Opened::Body(stored) => stored_bytes(&stored.content),
        Opened::Damaged(_) | Opened::Gone => 0,
    };
    if bytes <= LARGE {
        return Ok((opened, None));
    }
    drop(opened);
    let turn = turn_for(bytes).await;
    Ok((state.db().read_body(&body).await?, turn))
}
