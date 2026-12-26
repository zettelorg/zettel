//! The memory that content takes while something is made of it.
//!
//! **This is the only place where it is claimed.** Whoever reads a page, changes it or copies it for the API says
//! what that takes, by the [weight](weigh) of the page, and holds the [`Claim`] for as long as anything of it is
//! there: also in the work on the processor, which goes on when whoever asked has hung up. What the rooms hold,
//! and what is made of a page in the background, is counted in `collab`.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};
use tokio::time::timeout;
use zettel_api::{Block, UserId};
use zettel_doc::blocks::{held, weigh, weigh_json};

use super::refused::TOO_LARGE;
use crate::app_error::AppError;
use crate::http::lines::{Lines, Places, Turn};

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// What there is for work that takes at most [`SMALL`], and for all other work. Together it is a quarter of a
/// server with one GiB. Small work never waits for large work.
const FOR_SMALL: usize = 64 * MIB;
const FOR_LARGE: usize = 192 * MIB;

/// Up to this much, work is small. That is a page of some thousand blocks.
const SMALL: usize = 8 * MIB;

/// What a page may weigh after somebody has written to it. That is 20,000 blocks with some marks in each.
const MOST_OF_PAGE: usize = 48 * MIB;

/// What a request may bring that takes more than this is refused at once. With the page that it is for, it has to
/// fit in what there is.
const MOST_NEW: usize = FOR_LARGE / 2;

/// So long somebody waits. The work itself, and storing what was made, has to end in time as well.
const PATIENCE: Duration = Duration::from_secs(10);

/// One large thing at a time for each account, so that everybody else gets a turn after it.
const LARGE_THINGS: Places = Places {
    in_all: 64,
    for_each: 1,
};
/// Copies of pages. Each keeps what it has made, up to 64 MiB.
const COPIES: Places = Places {
    in_all: 2,
    for_each: 1,
};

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

/// Turns away a page that would weigh too much, and more than before: one that does so already can still be
/// changed, and made smaller.
pub(super) fn check_page(wanted: &[Block], before: usize) -> Result<(), AppError> {
    let wanted = weigh(wanted);
    if wanted > MOST_OF_PAGE && wanted > before {
        return Err(TOO_LARGE.into());
    }
    Ok(())
}

/// Turns away what somebody has sent if so much memory is needed to read it.
pub(super) fn check_new(bytes: usize) -> Result<(), AppError> {
    if bytes > MOST_NEW {
        return Err(TOO_LARGE.into());
    }
    Ok(())
}

/// Memory for one piece of work, until the last clone is dropped.
#[derive(Debug, Clone)]
pub(super) struct Claim(Arc<Held>);

#[derive(Debug)]
struct Held {
    bytes: usize,
    _memory: OwnedSemaphorePermit,
    _turn: Option<Turn>,
}

impl Claim {
    /// Whether it is enough for this too.
    pub(super) fn covers(&self, bytes: usize) -> bool {
        bytes <= self.0.bytes
    }
}

/// Where everybody waits for it.
#[derive(Debug, Clone)]
pub(crate) struct ContentMemory {
    small: Arc<Semaphore>,
    large: Arc<Semaphore>,
    turns: Lines<UserId>,
    copies: Lines<UserId>,
}

impl Default for ContentMemory {
    fn default() -> Self {
        Self {
            small: Arc::new(Semaphore::new(FOR_SMALL / KIB)),
            large: Arc::new(Semaphore::new(FOR_LARGE / KIB)),
            turns: Lines::new(LARGE_THINGS),
            copies: Lines::new(COPIES),
        }
    }
}

impl ContentMemory {
    /// Waits for so much. For something that is there and takes more than there is, it is all of it, and the work
    /// goes alone. Never ask for a second claim while you hold one: it may be your own that you wait for.
    ///
    /// # Errors
    ///
    /// `page_busy` if it takes too long.
    pub(super) async fn claim(&self, account: UserId, bytes: usize) -> Result<Claim, AppError> {
        let held = in_time(self.wait(account, bytes)).await?;
        Ok(Claim(Arc::new(held)))
    }

    /// Waits until this account may copy pages. Get it before any claim.
    pub(super) async fn copying(&self, account: UserId) -> Result<Turn, AppError> {
        in_time(self.copies.line(account).turn()).await
    }

    async fn wait(&self, account: UserId, bytes: usize) -> Result<Held, AcquireError> {
        let permits = |bytes: usize| u32::try_from(bytes.div_ceil(KIB)).unwrap_or(u32::MAX);
        if bytes <= SMALL {
            let memory = Arc::clone(&self.small).acquire_many_owned(permits(bytes));
            return Ok(Held {
                bytes,
                _memory: memory.await?,
                _turn: None,
            });
        }
        let turn = self.turns.line(account).turn().await?;
        let is_all = bytes >= FOR_LARGE;
        let memory = Arc::clone(&self.large).acquire_many_owned(permits(bytes.min(FOR_LARGE)));
        Ok(Held {
            bytes: if is_all { usize::MAX } else { bytes },
            _memory: memory.await?,
            _turn: Some(turn),
        })
    }
}

async fn in_time<T>(waiting: impl Future<Output = Result<T, AcquireError>>) -> Result<T, AppError> {
    let waited = timeout(PATIENCE, waiting).await;
    let turn = waited.map_err(|_elapsed| AppError::PageBusy)?;
    turn.map_err(|closed| AppError::Internal(closed.into()))
}

#[cfg(test)]
#[path = "memory_tests.rs"]
mod tests;
