//! How many exports run at a time, and the memory for what each keeps until its end.
//!
//! An export holds little of a page, and only for a moment: that is claimed where every reader claims it
//! (`content/memory.rs`). What it keeps for as long as it runs grows with the number of pages and files: where each
//! one goes in the archive, and the directory that a ZIP ends with. That is counted here, and an export that
//! would take more than there is for it is refused before its first byte.

use std::time::Duration;

use tokio::sync::OwnedSemaphorePermit;
use tokio::time::timeout;
use zettel_api::{ApiErrorCode, UserId};

use crate::app_error::AppError;
use crate::http::TIME_LIMIT;
use crate::http::fair::{FairLine, Place, Size};
use crate::http::turns::{COME_BACK, Room};
use crate::memory::Memory;
use crate::places::Places;

const MIB: usize = 1 << 20;

/// An export reads every page once and takes a connection for as long as somebody downloads it: a few at a time
/// on a server, and one for each account, so that the others get on.
const TURNS: Size = Size {
    in_all: Room {
        running: 4,
        waiting: 12,
    },
    for_each: Room {
        running: 1,
        waiting: 2,
    },
    around: &[],
    crowd: 0,
};

/// How many connections exports hold at most, with those that wait. `files/mod.rs` adds up all of them.
pub(crate) const CONNECTIONS: usize = TURNS.in_all.running + TURNS.in_all.waiting;

/// How long somebody waits for a turn. The plan of a large workspace takes a while after that, and the answer
/// has to begin in time (`http::TIME_LIMIT`).
const PATIENCE: Duration = Duration::from_secs(10);

/// How long an export waits for memory that other exports have.
const PATIENCE_FOR_MEMORY: Duration = Duration::from_secs(5);

/// The least that there is for what exports keep, on a server with little memory.
const LEAST: usize = 16 * MIB;

const TOO_MANY_PAGES: &str = "this server has not enough memory to export so many pages at once: export a \
     space or a page, or give the server more memory";

/// The right to export, until it is dropped.
pub(super) type Turn = Place<UserId>;

/// What the exports of a server share. Clones share it.
#[derive(Debug, Clone)]
pub struct Exports {
    turns: FairLine<UserId>,
    memory: Places,
    mib: usize,
}

impl Exports {
    /// A sixteenth of what the process may use is for what exports keep, all of them together.
    #[must_use]
    pub fn with(memory: Memory) -> Self {
        let mib = (memory.bytes() / 16).max(LEAST) / MIB;
        Self {
            turns: FairLine::new(TURNS),
            memory: Places::new(mib),
            mib,
        }
    }

    /// Waits until this account may export. Ask after it is known that it may read what it asks for.
    ///
    /// # Errors
    ///
    /// `rate_limited` if that takes too long, or too many wait.
    pub(super) async fn turn(&self, user: UserId) -> Result<Turn, AppError> {
        self.turns.turn(user, PATIENCE).await
    }

    /// Memory for one export, which has none yet.
    pub(super) fn memory(&self) -> Kept {
        Kept {
            places: self.memory.clone(),
            all: self.mib,
            held: None,
            mib: 0,
        }
    }
}

// Whoever has waited for both has half of the time left to read the tree.
const _: () =
    assert!((PATIENCE.as_secs() + PATIENCE_FOR_MEMORY.as_secs()) * 2 <= TIME_LIMIT.as_secs());

/// The memory that one export has for what it keeps, until it is dropped.
#[derive(Debug)]
pub(super) struct Kept {
    places: Places,
    /// What there is for all exports, in MiB.
    all: usize,
    held: Option<OwnedSemaphorePermit>,
    mib: usize,
}

impl Kept {
    /// As on a server that has nothing for exports.
    #[cfg(test)]
    pub(super) fn of_nothing() -> Self {
        Self {
            places: Places::new(0),
            all: 0,
            held: None,
            mib: 0,
        }
    }

    /// Takes more, so that it has `bytes` in all. It never gives any back.
    ///
    /// # Errors
    ///
    /// `conflict` for more than there is for all exports together, which no waiting helps. `rate_limited` if
    /// other exports have it now, and keep it for too long.
    pub(super) async fn grow_to(&mut self, bytes: usize) -> Result<(), AppError> {
        let wanted = bytes.div_ceil(MIB);
        if wanted <= self.mib {
            return Ok(());
        }
        if wanted > self.all {
            return Err(AppError::refused(ApiErrorCode::Conflict, TOO_MANY_PAGES));
        }
        let more = u32::try_from(wanted - self.mib).unwrap_or(u32::MAX);
        // It waits with what it has, and so may others: that ends for each of them when the time is over.
        let waited = timeout(PATIENCE_FOR_MEMORY, self.places.take(more)).await;
        let busy = || AppError::RateLimited { wait: COME_BACK };
        let mut taken = waited
            .map_err(|_elapsed| busy())?
            .map_err(|closed| AppError::Internal(closed.into()))?;
        if let Some(held) = self.held.take() {
            taken.merge(held);
        }
        self.held = Some(taken);
        self.mib = wanted;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use futures_util::FutureExt as _;

    use super::*;
    use crate::ApiError;

    fn code(error: AppError) -> ApiErrorCode {
        ApiError::from(error).code()
    }

    #[tokio::test(start_paused = true)]
    async fn exports_share_a_sixteenth_of_the_memory_and_no_more() {
        let exports = Exports::with(Memory::from_mib(1024));
        let (mut first, mut second) = (exports.memory(), exports.memory());
        first.grow_to(40 * MIB).await.unwrap();
        // Less than it has is nothing new.
        first.grow_to(MIB).now_or_never().unwrap().unwrap();
        second.grow_to(24 * MIB).await.unwrap();
        // All of it is taken now: whoever wants more waits, and is told to come back.
        let refused = second.grow_to(24 * MIB + 1).await.unwrap_err();
        assert_eq!(code(refused), ApiErrorCode::RateLimited);
        drop(first);
        second.grow_to(64 * MIB).await.unwrap();
        // More than there is for all of them is refused at once, and in other words.
        let refused = second.grow_to(64 * MIB + 1).now_or_never().unwrap();
        assert_eq!(code(refused.unwrap_err()), ApiErrorCode::Conflict);
        drop(second);
        exports.memory().grow_to(64 * MIB).await.unwrap();
    }

    #[tokio::test]
    async fn a_small_server_can_export_as_well() {
        let exports = Exports::with(Memory::from_mib(256));
        exports.memory().grow_to(LEAST).await.unwrap();
    }

    #[tokio::test(start_paused = true)]
    async fn one_account_exports_one_thing_at_a_time() {
        let exports = Exports::with(Memory::from_mib(1024));
        let (ana, ben) = (UserId::generate(), UserId::generate());
        let first = exports.turn(ana).await.unwrap();
        assert!(exports.turn(ana).now_or_never().is_none(), "two at once");
        let of_ben = exports.turn(ben).now_or_never().expect("he waits");
        let refused = exports.turn(ana).await.unwrap_err();
        assert_eq!(code(refused), ApiErrorCode::RateLimited);
        // Whoever hangs up gives the turn back.
        drop(first);
        exports.turn(ana).now_or_never().unwrap().unwrap();
        drop(of_ben);
    }
}
