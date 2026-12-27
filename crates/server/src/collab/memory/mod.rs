//! What open pages take in memory, and who makes way when there is not enough.
//!
//! Everything is counted as what it takes, and not as the bytes that are stored, which can be a twentieth of that.
//! Of every five bytes that the process may use, two are left out: when pages go, the memory between what stays
//! cannot be given back at once, and is of use only for the next pages. The rest is divided like this:
//!
//! - **Half** is for what is there for as long as a page is open: its document, and the room around it.
//! - **A quarter** is for jobs, which load a page a second time to make something from it: in the background, and
//!   for requests that read, change or copy a large page (`content.rs`).
//! - **A tenth** is for what is on its way: edits that are not saved, and frames for clients that have not read
//!   them.
//! - What is left is for everything else, such as connections.
//!
//! For pages, and for what is on its way, nobody gets more than what is left for everybody else: see `ledger.rs`. If
//! something is missing for a page, those that nobody has open any more go first, and at once. After that, whoever has
//! far more than the one who asks loses one: see `claim.rs`. Whose a page is that many have open, `room/footprint.rs`
//! says.

mod claim;
mod content;
mod jobs;
mod ledger;
mod looking;
mod making_way;
mod slow;

pub(super) use claim::{FOR_READERS, FOR_SAVES};
pub(crate) use content::ForContent;
pub(crate) use jobs::{Job, Jobs};
pub(super) use ledger::{Amounts, Ledger, Load, Owner, Party, Payer, Purpose};
pub(super) use making_way::{Candidate, Occupied};
pub(super) use slow::SlowReaders;

use crate::Memory;
use looking::Looking;

/// What a room takes without its document: the task, its queues, and small things that are allocated for it.
pub(super) const ROOM: usize = 48 << 10;

#[derive(Debug)]
pub(super) struct Pools {
    pub(super) open: Ledger,
    pub(super) moving: Ledger,
    pub(super) slow: SlowReaders,
    looking: Looking,
    pub(super) jobs: Jobs,
}

impl Pools {
    pub(super) fn new(memory: Memory) -> Self {
        let all = memory.bytes() / 5 * 3;
        Self {
            open: Ledger::with_reserve(all / 2),
            moving: Ledger::new(all / 10),
            slow: SlowReaders::default(),
            looking: Looking::default(),
            jobs: Jobs::new(all / 4),
        }
    }

    /// The memory that one document may take. A larger one could not be settled, so it cannot grow any more.
    pub(super) fn most_of_page(&self) -> usize {
        self.jobs.largest()
    }
}
