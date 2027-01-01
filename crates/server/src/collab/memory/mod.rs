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
//! Where search by meaning is on, its model has memory of its own ([`MeaningPlan`](crate::MeaningPlan)), which the open
//! pages do without.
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

/// The memory that search by meaning has beside the open pages. It changes with the model that an admin of the server has chosen.
#[derive(Debug, Clone)]
pub struct Beside {
    memory: Memory,
    /// `None` where there are no pages.
    open: Option<Ledger>,
}

impl Beside {
    /// For a server without open pages.
    #[must_use]
    pub fn nothing() -> Self {
        Self {
            memory: Memory::from_mib(0),
            open: None,
        }
    }

    /// Takes so many bytes from now on, in place of what it had. Ask for more before it is used, and for less once it is
    /// given back: pages that are open stay, and make way when somebody opens another one.
    pub(crate) fn take(&self, bytes: usize) {
        if let Some(open) = &self.open {
            open.resize(for_open_pages(self.memory, bytes));
        }
    }
}

/// `beside` comes off the part for open pages alone: those make way for each other, and a page that is closed is only loaded
/// again. The part for jobs says how large a page can be, and has to be enough for whoever writes a search index, so nobody
/// notices a model there.
fn for_open_pages(memory: Memory, beside: usize) -> usize {
    (usable(memory) / 2).saturating_sub(beside / 5 * 3)
}

fn usable(memory: Memory) -> usize {
    memory.bytes() / 5 * 3
}

#[derive(Debug)]
pub(super) struct Pools {
    pub(super) open: Ledger,
    pub(super) moving: Ledger,
    pub(super) slow: SlowReaders,
    looking: Looking,
    pub(super) jobs: Jobs,
}

impl Pools {
    /// `beside` is what the model behind search by meaning takes: see [`Beside`].
    pub(super) fn new(memory: Memory, beside: usize) -> Self {
        let all = usable(memory);
        Self {
            open: Ledger::with_reserve(for_open_pages(memory, beside)),
            moving: Ledger::new(all / 10),
            slow: SlowReaders::default(),
            looking: Looking::default(),
            jobs: Jobs::new(all / 4),
        }
    }

    pub(super) fn beside(&self, memory: Memory) -> Beside {
        let open = Some(self.open.clone());
        Beside { memory, open }
    }

    /// The memory that one document may take. A larger one could not be settled, so it cannot grow any more.
    pub(super) fn most_of_page(&self) -> usize {
        self.jobs.largest()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whoever turns search by meaning on finds pages that were too large before as they were, and none that is too large now.
    #[test]
    fn a_model_takes_its_memory_of_the_open_pages_alone() {
        let mib = 1 << 20;
        for all in [640, 1024, 4096] {
            let memory = Memory::from_mib(all);
            let (without, with) = (Pools::new(memory, 0), Pools::new(memory, all * mib / 4));
            assert_eq!(with.most_of_page(), without.most_of_page());
            assert_eq!(with.jobs.size(), without.jobs.size());
            assert_eq!(with.moving.size(), without.moving.size());
            assert!(with.open.size() * 2 >= without.open.size(), "{all}");
            assert!(with.open.size() < without.open.size());

            // The model is exchanged for one of somebody else while the server runs.
            let beside = with.beside(memory);
            beside.take(0);
            assert_eq!(with.open.size(), without.open.size());
            assert_eq!(with.open.most(), without.open.most());
            without.beside(memory).take(all * mib / 4);
            assert!(without.open.size() < with.open.size());
        }
    }
}
