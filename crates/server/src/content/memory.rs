//! The memory that content takes while something is made of it.
//!
//! **This is the only place where it is claimed.** Whoever reads a page, changes it or copies it for the API says
//! what that takes, by the [weight](weigh) of the page, and holds the [`Claim`] for as long as anything of it is
//! there: also in the work on the processor, which goes on when whoever asked has hung up. It comes out of what
//! `collab` has for all pages, see `collab/memory`.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};
use tokio::time::{Instant, timeout, timeout_at};
use zettel_api::{Block, UserId, WorkspaceId};
use zettel_collab::EditName;
use zettel_db::body::BodyRef;
use zettel_db::{DbError, Scope};
use zettel_doc::blocks::{held, weigh, weigh_json};

use super::refused::{TOO_LARGE, TOO_MUCH_TO_READ, cannot_write};
use crate::AppState;
use crate::app_error::AppError;
use crate::collab::{Collab, ForContent, USUALLY, VersionTurn};
use crate::http::Network;
use crate::http::fair::Key as _;
use crate::http::lines::{Line, Lines, Places, Turn};
use crate::http::turns::Lanes;

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// So long somebody waits. The work itself, and storing what was made, has to end in time as well.
pub(crate) const PATIENCE: Duration = Duration::from_secs(10);

/// One large thing at a time for each account, so that everybody else gets a turn after it.
const LARGE_THINGS: Places = Places {
    in_all: 64,
    for_each: 1,
};
/// Texts of more than 1 MiB on their way in, up to 8 MiB each. What they become is claimed when they are here.
const SENDING: Places = Places {
    in_all: 8,
    for_each: 1,
};
/// Copies of pages. Each keeps what it has made: see [`most_of_copies`].
const COPIES: Places = Places {
    in_all: 2,
    for_each: 1,
};

/// Pages that are looked at because they are damaged. How much memory that takes nobody knows before.
const RECOVERIES: Places = Places {
    in_all: 1,
    for_each: 1,
};

/// Large pages for visitors with public links. They never wait in the line of an account, nor is it slower for
/// them.
const VISITS: Places = Places {
    in_all: 2,
    for_each: 1,
};

/// Who wants something, and where. All claims are for somebody.
pub(super) type Whose = (WorkspaceId, UserId);

pub(super) fn whose(scope: &Scope) -> Whose {
    (scope.workspace_id(), scope.user_id())
}

/// How large a page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Size {
    /// What its document takes, mostly because of the things in it.
    pub(super) weight: usize,
    /// How long it is as it is written down. Of a long text there are several copies for a while.
    pub(super) bytes: usize,
}

impl Size {
    pub(super) fn of_blocks(blocks: &[Block]) -> Self {
        Self {
            weight: weigh(blocks),
            bytes: held(blocks),
        }
    }

    pub(super) fn of_json(blocks: &str) -> Self {
        Self {
            weight: weigh_json(blocks),
            bytes: blocks.len(),
        }
    }

    /// Of blocks of which nothing is known but how long their JSON is. They weigh at least that much.
    pub(super) const fn of_length(bytes: usize) -> Self {
        Self {
            weight: bytes,
            bytes,
        }
    }

    /// Of a document of which nothing is known but how much is stored of it.
    pub(super) const fn of_stored(bytes: usize) -> Self {
        Self {
            weight: bytes.saturating_mul(USUALLY),
            bytes,
        }
    }
}

/// What is done with a page. Tests measure what each takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Work {
    /// It is there as blocks, and becomes Markdown or is compared with others.
    Blocks,
    /// Its document is loaded, and becomes blocks.
    Document,
    /// Blocks become a new document, which is loaded once to prove that it is right.
    Anew,
    /// All of that: the document is loaded, and a new one is made of what is in it.
    Copy,
}

impl Work {
    /// The memory that it takes at its peak.
    pub(super) const fn takes(self, Size { weight, bytes }: Size) -> usize {
        let (halves, copies) = match self {
            Self::Blocks => (2, 4),
            Self::Document => (5, 4),
            Self::Anew => (9, 6),
            Self::Copy => (11, 6),
        };
        weight.saturating_mul(halves) / 2 + bytes.saturating_mul(copies) + 64 * KIB
    }
}

/// What an export makes of a page beside reading it: its text, its file for Zettel, and both as they are packed
/// into the archive. A test measures it.
pub(super) const fn for_export(size: Size) -> usize {
    size.bytes.saturating_mul(3)
}

/// The most that a page may weigh here after somebody has written to it.
pub(super) fn most_of_page(state: &AppState) -> usize {
    let room = state.collab().room_for_content();
    room.map_or(usize::MAX, |room| room.page)
}

/// Turns away a page that would weigh more than that, and more than before: one that does so already can still be
/// changed, and made smaller.
pub(super) fn check_page(most: usize, wanted: &[Block], before: usize) -> Result<(), AppError> {
    let wanted = weigh(wanted);
    if wanted > most && wanted > before {
        return Err(TOO_LARGE.into());
    }
    Ok(())
}

/// Turns away what somebody has sent if so much memory is needed to read it. With the page that it is for, it has to
/// fit in what there is.
pub(super) fn check_new(state: &AppState, bytes: usize) -> Result<(), AppError> {
    if is_too_much(state, bytes) {
        return Err(TOO_MUCH_TO_READ.into());
    }
    Ok(())
}

/// Whether so much memory is needed for what is new that it is refused.
pub(super) fn is_too_much(state: &AppState, bytes: usize) -> bool {
    let room = state.collab().room_for_content();
    room.is_some_and(|room| bytes > room.all / 3 * 2)
}

/// The most that the copies of one request take together, as they are stored. That is what is kept of all pages
/// while the next one is made.
pub(super) fn most_of_copies(state: &AppState) -> usize {
    let room = state.collab().room_for_content();
    room.map_or(0, |room| room.all / 4).min(64 * MIB)
}

/// Memory for one piece of work, until the last clone is dropped.
#[derive(Debug, Clone)]
pub(crate) struct Claim(Arc<Held>);

#[derive(Debug)]
struct Held {
    memory: Memory,
    _turn: Option<Turn>,
}

#[derive(Debug)]
enum Memory {
    Counted(ForContent),
    /// On a server without rooms one large thing is done after the other.
    Alone(Option<OwnedSemaphorePermit>),
}

impl Claim {
    /// Whether it is enough for this too.
    pub(super) fn covers(&self, bytes: usize) -> bool {
        match &self.0.memory {
            Memory::Counted(memory) => memory.covers(bytes),
            Memory::Alone(turn) => turn.is_some() || !Collab::is_large(bytes),
        }
    }
}

/// Where everybody waits for their turn.
#[derive(Debug, Clone)]
pub(crate) struct ContentTurns {
    large: Lines<UserId>,
    sending: Lines<UserId>,
    copies: Lines<UserId>,
    recoveries: Lines<UserId>,
    visits: Lines<Network>,
    alone: Arc<Semaphore>,
    /// One for each name of a change.
    named: Lanes<([u8; 32], UserId)>,
}

impl Default for ContentTurns {
    fn default() -> Self {
        Self {
            large: Lines::new(LARGE_THINGS),
            sending: Lines::new(SENDING),
            copies: Lines::new(COPIES),
            recoveries: Lines::new(RECOVERIES),
            visits: Lines::new(VISITS),
            alone: Arc::new(Semaphore::new(1)),
            named: Lanes::default(),
        }
    }
}

/// Waits for so much. Something that takes more than there is goes alone. Never ask for a second claim while you hold
/// one: it may be your own that you wait for.
///
/// # Errors
///
/// `page_busy` if it takes too long.
pub(super) async fn claim(state: &AppState, whose: Whose, bytes: usize) -> Result<Claim, AppError> {
    let (workspace, account) = whose;
    let line = state.content_turns().large.line(account);
    claim_in(state, line, (workspace, Some(account)), bytes).await
}

/// The same for a page that a visitor reads, whose blocks are stored as `json`.
pub(crate) async fn claim_for_visitor(
    state: &AppState,
    (workspace, network): (WorkspaceId, Network),
    json: &str,
) -> Result<Claim, AppError> {
    let bytes = Work::Blocks.takes(Size::of_json(json));
    let line = state.content_turns().visits.line(network.largest());
    claim_in(state, line, (workspace, None), bytes).await
}

/// `line` is where something large waits.
async fn claim_in(
    state: &AppState,
    line: Line,
    whose: (WorkspaceId, Option<UserId>),
    bytes: usize,
) -> Result<Claim, AppError> {
    let until = Instant::now() + PATIENCE;
    let (turns, is_large) = (state.content_turns(), Collab::is_large(bytes));
    let turn = match is_large {
        true => Some(in_time(until, line.turn()).await?),
        false => None,
    };
    let memory = if state.collab().room_for_content().is_some() {
        let rest = until.saturating_duration_since(Instant::now());
        let memory = state.collab().claim_for_content(whose, bytes, rest).await;
        Memory::Counted(memory.ok_or(AppError::PageBusy)?)
    } else if is_large {
        let alone = Arc::clone(&turns.alone).acquire_owned();
        Memory::Alone(Some(in_time(until, alone).await?))
    } else {
        Memory::Alone(None)
    };
    let held = Held {
        memory,
        _turn: turn,
    };
    Ok(Claim(Arc::new(held)))
}

/// What is claimed for the blocks of a page before anybody knows how long they are. Most pages are not longer, so they are
/// read with one question.
const USUAL_LENGTH: usize = 32 * KIB;

/// Longer than the JSON of any page.
const LONGEST: usize = 1 << 30;

/// The memory for the JSON of blocks that is about so long, before it is read. `takes` says what is done with them.
pub(super) fn before_reading(length: Option<usize>, takes: impl Fn(Size) -> usize) -> usize {
    // `most_to_read` finds it by doubling.
    let length = length.map_or(USUAL_LENGTH, |bytes| bytes.max(USUAL_LENGTH) * 2);
    takes(Size::of_length(length))
}

/// How long the JSON of blocks may be for somebody with this claim to read it: at least half of what the claim is enough
/// for. `None`: the claim is for something small.
pub(super) fn most_to_read(claim: &Claim, takes: impl Fn(Size) -> usize) -> Option<usize> {
    let lengths = std::iter::successors(Some(USUAL_LENGTH), |length| Some(length * 2));
    let is_enough = |length: &usize| claim.covers(takes(Size::of_length(*length)));
    let lengths = lengths.take_while(|length| *length <= LONGEST);
    lengths.take_while(is_enough).last()
}

/// Waits until this account may send a large text. Get it before any claim.
pub(super) async fn sending(state: &AppState, account: UserId) -> Result<Turn, AppError> {
    let until = Instant::now() + PATIENCE;
    in_time(until, state.content_turns().sending.line(account).turn()).await
}

/// Waits until this account may copy pages. Get it before any claim.
pub(super) async fn copying(state: &AppState, account: UserId) -> Result<Turn, AppError> {
    let until = Instant::now() + PATIENCE;
    in_time(until, state.content_turns().copies.line(account).turn()).await
}

/// Waits until nobody else looks at a damaged page. Get it before any claim.
pub(super) async fn recovering(state: &AppState, account: UserId) -> Result<Turn, AppError> {
    let until = Instant::now() + PATIENCE;
    in_time(until, state.content_turns().recoveries.line(account).turn()).await
}

/// Waits until nobody else replaces what is on this page, or keeps a version of it. For the moment in which a version is
/// kept and the room is asked: it saves the text of others meanwhile.
///
/// # Errors
///
/// `page_busy` if that takes too long.
pub(super) async fn replacing(state: &AppState, body: BodyRef) -> Result<VersionTurn, AppError> {
    let waited = timeout(PATIENCE, state.collab().version_turn(body)).await;
    waited
        .map_err(|_elapsed| AppError::PageBusy)?
        .ok_or_else(cannot_write)
}

/// Waits until nobody else makes the change with this name. The same request can come again while the first one is on
/// its way to the database, though nobody waits for its answer any more.
///
/// # Errors
///
/// `outcome_unknown` if that takes too long: it may still be made.
pub(super) async fn turn_of(
    state: &AppState,
    name: EditName,
) -> Result<OwnedSemaphorePermit, AppError> {
    let lane = state
        .content_turns()
        .named
        .lane((name.key, name.account), 1);
    let waited = timeout(PATIENCE, lane.acquire_owned()).await;
    let turn = waited.map_err(|_elapsed| {
        let error = anyhow::anyhow!("the same change is still being made");
        DbError::OutcomeUnknown(error)
    })?;
    turn.map_err(|closed| AppError::Internal(closed.into()))
}

async fn in_time<T>(
    until: Instant,
    waiting: impl Future<Output = Result<T, AcquireError>>,
) -> Result<T, AppError> {
    let waited = timeout_at(until, waiting).await;
    let turn = waited.map_err(|_elapsed| AppError::PageBusy)?;
    turn.map_err(|closed| AppError::Internal(closed.into()))
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
