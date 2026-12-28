//! The memory that an import takes, out of what the server has for everything large: see `collab/memory`.
//!
//! People who type come first. So an import asks for all that it needs for one step at once, takes it only if it is
//! there and nobody waits for it, and gives it back after the step. Nothing that is open is ever closed for it.
//!
//! On a server that is never quite idle that could go on for ever. After [`MOST_REFUSED`] times it takes its place in
//! the queue with all others, once, for one step. Whoever is in that queue holds nothing of what it gives out, and that
//! is why [`Purse::share`] is only for somebody who has nothing: there is one share for the export and for the work on
//! it.

use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use tokio::time::sleep;
use uuid::Uuid;
use zettel_api::{UserId, WorkspaceId};

use super::archive::MOST_HELD;
use crate::collab::{Collab, ForContent};

const MIB: usize = 1 << 20;

/// Between two times.
const ASK_AGAIN: Duration = Duration::from_millis(250);

/// How often it asks before the next import has its turn, which may need less.
const ASKED_IN_A_TURN: u32 = 4;

/// How often it is refused, with no step done in between, before it waits in the queue. That is some minutes.
const MOST_REFUSED: u32 = 1_000;

/// In the queue it is a matter of what others do, and they are all done after a while.
const IN_THE_QUEUE: Duration = Duration::from_secs(60 * 60);

/// The least that is asked for. Anything smaller comes from what is for edits on their way.
const LEAST: usize = 9 * MIB;

/// What an import may have on a server that counts nothing.
const UNCOUNTED: usize = 512 * MIB;

/// Memory that counts for an import, until it is dropped.
#[derive(Debug)]
pub(super) struct Share {
    /// `None` on a server that counts nothing.
    _memory: Option<ForContent>,
    pub(super) bytes: usize,
    /// Whether there is no more on this server.
    pub(super) is_all: bool,
}

/// Where the shares come from.
#[derive(Debug)]
pub(super) struct Purse {
    collab: Collab,
    /// How often in a row there was not enough.
    refused: AtomicU32,
    most_refused: u32,
}

impl Purse {
    pub(super) fn new(collab: Collab) -> Self {
        Self {
            collab,
            refused: AtomicU32::new(0),
            most_refused: MOST_REFUSED,
        }
    }

    /// For tests, which cannot wait for minutes.
    #[cfg(test)]
    pub(super) fn with_patience(collab: Collab, most_refused: u32) -> Self {
        Self {
            most_refused,
            ..Self::new(collab)
        }
    }

    /// How much memory one page may take that somebody opens.
    pub(super) fn most_of_page(&self) -> usize {
        let room = self.collab.room_for_content();
        room.map_or(usize::MAX, |room| room.page)
    }

    /// How much memory an export itself may take when it is open. The rest is for the work on it, and all of it is asked
    /// for: more than there is would count for nobody.
    pub(super) fn most_held(&self) -> usize {
        MOST_HELD.min(self.all() / 5 * 4)
    }

    fn all(&self) -> usize {
        self.collab
            .room_for_content()
            .map_or(UNCOUNTED, |room| room.all)
    }

    /// So much memory, or all that there is if that is less. `None` if others need it now. Whoever asks has to have
    /// given back everything before.
    pub(super) async fn share(&self, workspace: WorkspaceId, bytes: usize) -> Option<Share> {
        if self.refused.load(Ordering::Relaxed) >= self.most_refused {
            let share = self.ask(workspace, bytes, IN_THE_QUEUE).await;
            if share.is_none() {
                self.got_on();
            }
            return share;
        }
        for _ in 0..ASKED_IN_A_TURN {
            let share = self.ask(workspace, bytes, Duration::ZERO).await;
            if share.is_some() {
                return share;
            }
            self.refused.fetch_add(1, Ordering::Relaxed);
            sleep(ASK_AGAIN).await;
        }
        None
    }

    /// The same share once more, after it was given back, if it is still there and nobody waits for it.
    pub(super) async fn again(&self, workspace: WorkspaceId, bytes: usize) -> Option<Share> {
        self.ask(workspace, bytes, Duration::ZERO).await
    }

    /// A step is done, so the next one has time again.
    pub(super) fn got_on(&self) {
        self.refused.store(0, Ordering::Relaxed);
    }

    async fn ask(&self, workspace: WorkspaceId, bytes: usize, patience: Duration) -> Option<Share> {
        let all = self.all();
        let bytes = bytes.clamp(LEAST.min(all), all);
        let is_all = bytes == all;
        if self.collab.room_for_content().is_none() {
            return Some(Share {
                _memory: None,
                bytes,
                is_all,
            });
        }
        // What is large counts for nobody in particular.
        let whose = (workspace, Some(UserId(Uuid::nil())));
        let memory = self.collab.claim_for_content(whose, bytes, patience).await;
        memory.map(|memory| Share {
            _memory: Some(memory),
            bytes,
            is_all,
        })
    }
}
