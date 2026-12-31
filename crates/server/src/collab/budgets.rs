//! What one account, one workspace and one page may use of a server that others use as well.

use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::{Semaphore, watch};
use zettel_api::{PageId, UserId, WorkspaceId};
use zettel_collab::Allowance;

use super::memory::{Ledger, Load, Owner, Payer, Purpose};
use crate::http::buckets::{Buckets, Rate};
use crate::http::lines::{Lines, Places};
use crate::http::{Share, Shares};

const KIB: usize = 1 << 10;

/// Sockets of pages, on the whole server. They are shared like memory: see `memory/ledger.rs`.
pub(super) const SOCKETS: usize = 4_000;
const SOCKETS_OF_ACCOUNT: usize = 64;
/// So many tabs with the same page.
const SOCKETS_OF_ACCOUNT_ON_PAGE: usize = 8;
/// A page in a room for everybody in the house.
pub(super) const SOCKETS_ON_PAGE: usize = 1_000;
/// Sockets that are opened only to say that there is no place.
const REFUSALS: usize = 200;
const REFUSALS_OF_ACCOUNT: usize = 8;

/// How much one account may add to the logs, which are kept for a week. An hour of typing needs less than
/// one MiB. An attempt is one KiB.
const LOGGED: Rate = Rate {
    size: 256 << 10,
    // 64 MiB in an hour.
    refill: Duration::from_micros(54_931),
};
/// The same for what brought nothing new, or made the server read a page again. 64 MiB in a minute.
const REPEATED: Rate = Rate {
    size: 256 << 10,
    refill: Duration::from_micros(915),
};
/// Updates that broke a document.
const FAULTS: Rate = Rate {
    size: 3,
    refill: Duration::from_secs(200),
};
/// Client ids that are new on a page, so that nobody can make one start over, or use them up, alone.
const NEW_CLIENTS: Rate = Rate {
    size: 300,
    refill: Duration::from_mins(1),
};

/// Sockets that read the log at the same time.
const CATCH_UPS: Places = Places {
    in_all: 8,
    for_each: 2,
};
/// From this size on, a document takes so long to make that others on its page would notice.
pub(super) const LARGE_DOCUMENT: usize = 1 << 20;
/// How many people get a large document from the same room at once. Making it takes up to 100 ms, and whoever
/// types on that page waits meanwhile.
const DOCUMENTS_OF_PAGE: Places = Places {
    in_all: SOCKETS,
    for_each: 1,
};
/// Pages that are read to be opened. After a restart that is all of them.
const OPENINGS: Places = Places {
    in_all: 8,
    for_each: 6,
};
/// Pages of which something is made. The database has three connections for this.
const SETTLING: usize = 3;

/// Whom a socket counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Counted {
    All,
    Page(PageId),
    Account(UserId),
    AccountOnPage(UserId, PageId),
}

/// Why there is no place for a socket.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum NoPlace {
    /// Because of what this account has open.
    OfAccount,
    OnPage,
    Anywhere,
}

/// The place of a socket, until it is dropped.
#[derive(Debug)]
pub(super) struct Place {
    _of_all: Load,
    _of_page: Share<Counted>,
    _of_account: Share<Counted>,
}

/// What is counted over time.
#[derive(Debug)]
struct OverTime {
    logged: Buckets<UserId>,
    repeated: Buckets<UserId>,
    faults: Buckets<UserId>,
    new_clients: Buckets<(UserId, PageId)>,
}

/// Every limit over more than one room, except for memory.
///
/// Whoever holds one of these while they wait for another makes everybody wait who needs the first. So there is one
/// order, and nobody waits for something while they hold what comes after it:
///
/// 1. A seat in a room, of which there are enough.
/// 2. Memory, see [`Pools`](super::memory::Pools).
/// 3. The turn to keep versions of a page ([`VersionTurn`](super::VersionTurn)), and then the page for oneself
///    ([`OpenPage::alone`](super::OpenPage::alone)). Whoever has one of these has all the memory that they need: the page is
///    given only for it, and if it turns out to be too little, they let go of all, and begin again with more. A job has what
///    comes next in hand when it needs the turn, so it does not wait for it: it takes it if it is free, or is done again.
///    What it asks the room meanwhile is answered also while somebody has the page for themselves.
/// 4. A turn to read from the database: `openings`, `catch_ups` or `settling`. The first two are given back as
///    soon as that was read, and not when a client has taken it. A job keeps its turn until it has stored what it
///    made.
/// 5. The processor, see [`Cpu`](crate::Cpu).
/// 6. The turn to make a large document in a room: `documents_of_page`. It goes to the room with the request, and
///    ends there.
#[derive(Debug)]
pub(super) struct Budgets {
    sockets: Ledger,
    shares: Shares<Counted>,
    refusals: Shares<Counted>,
    moving: Ledger,
    over_time: OverTime,
    /// Goes up when an account may do less than before, in all of its rooms.
    changes: watch::Sender<u64>,
    pub(super) catch_ups: Lines<UserId>,
    pub(super) documents_of_page: Lines<PageId>,
    pub(super) openings: Lines<WorkspaceId>,
    pub(super) settling: Arc<Semaphore>,
}

impl Budgets {
    /// `moving` counts what is on its way, and there are places for so many `sockets`.
    pub(super) fn new(moving: Ledger, sockets: usize) -> Self {
        Self {
            sockets: Ledger::new(sockets),
            shares: Shares::default(),
            refusals: Shares::default(),
            moving,
            over_time: OverTime {
                logged: Buckets::new(LOGGED),
                repeated: Buckets::new(REPEATED),
                faults: Buckets::new(FAULTS),
                new_clients: Buckets::new(NEW_CLIENTS),
            },
            changes: watch::Sender::new(0),
            catch_ups: Lines::new(CATCH_UPS),
            documents_of_page: Lines::new(DOCUMENTS_OF_PAGE),
            openings: Lines::new(OPENINGS),
            settling: Arc::new(Semaphore::new(SETTLING)),
        }
    }

    /// For a socket that is opened only to say that there is no place.
    pub(super) fn refusal(&self, payer: Payer) -> Option<Share<Counted>> {
        let mut wanted = vec![(Counted::All, REFUSALS)];
        let account = payer.account.map(Counted::Account);
        wanted.extend(account.map(|account| (account, REFUSALS_OF_ACCOUNT)));
        self.refusals.take(wanted)
    }

    pub(super) fn place(&self, payer: Payer, page: PageId) -> Result<Place, NoPlace> {
        let of_page = vec![(Counted::Page(page), SOCKETS_ON_PAGE)];
        let of_page = self.shares.take(of_page).ok_or(NoPlace::OnPage)?;
        let of_account = payer.account.into_iter().flat_map(|user| {
            [
                (Counted::Account(user), SOCKETS_OF_ACCOUNT),
                (
                    Counted::AccountOnPage(user, page),
                    SOCKETS_OF_ACCOUNT_ON_PAGE,
                ),
            ]
        });
        let of_account = self.shares.take(of_account.collect());
        let of_account = of_account.ok_or(NoPlace::OfAccount)?;
        let of_all = self.sockets.take(payer, Purpose::Have, 1);
        Ok(Place {
            _of_page: of_page,
            _of_account: of_account,
            _of_all: of_all.map_err(|_shortage| NoPlace::Anywhere)?,
        })
    }

    /// For what is on its way because of a room, whoever it is for.
    pub(super) fn room_load(&self, workspace: WorkspaceId) -> Load {
        let owners = vec![Owner::All, Owner::Workspace(workspace)];
        self.moving.weigh(owners, 0)
    }

    /// For what of it is because of one account.
    pub(super) fn account_load(&self, user: UserId) -> Load {
        self.moving.weigh(vec![Owner::Account(user)], 0)
    }

    /// Counts what an account sends to pages, of which most ends in their logs. `false`: it was too much.
    pub(super) fn log(&self, user: UserId, kib: u32, now: Instant) -> bool {
        self.over_time.logged.take_many(&user, kib, now).is_ok()
    }

    /// The same for about so many bytes, or how long it takes until there is room for them again.
    pub(super) fn store(&self, user: UserId, bytes: usize, now: Instant) -> Result<(), Duration> {
        self.over_time.logged.take_many(&user, kib(bytes), now)
    }

    /// Gives that back, because nothing was stored after all.
    pub(super) fn store_nothing(&self, user: UserId, bytes: usize) {
        self.over_time.logged.give_back_many(&user, kib(bytes));
    }

    /// Counts what an account made the server do for nothing. `false`: it was too much.
    pub(super) fn repeat(&self, user: UserId, bytes: usize, now: Instant) -> bool {
        let repeated = &self.over_time.repeated;
        repeated.take_many(&user, kib(bytes), now).is_ok()
    }

    /// Whether an account may send anything at the moment.
    pub(super) fn may_send(&self, user: UserId, now: Instant) -> bool {
        left(&self.over_time.logged, &user, now).is_ok()
            && left(&self.over_time.repeated, &user, now).is_ok()
    }

    /// Counts an update that broke a document.
    pub(super) fn strike(&self, user: UserId, now: Instant) {
        // Whoever has none left is paused already.
        let _ = self.over_time.faults.take(&user, now);
        if left(&self.over_time.faults, &user, now).is_err() {
            self.changes.send_modify(|changes| *changes += 1);
        }
    }

    pub(super) fn new_client(&self, user: UserId, page: PageId, now: Instant) {
        // The same.
        let _ = self.over_time.new_clients.take(&(user, page), now);
    }

    /// What an account may do on a page now, and until when that is so, if it may do less than others.
    pub(super) fn allowance(
        &self,
        user: UserId,
        page: PageId,
        now: Instant,
    ) -> (Allowance, Option<Instant>) {
        if let Err(wait) = left(&self.over_time.faults, &user, now) {
            return (Allowance::Reading, Some(now + wait));
        }
        if let Err(wait) = left(&self.over_time.new_clients, &(user, page), now) {
            return (Allowance::KnownClients, Some(now + wait));
        }
        (Allowance::Everything, None)
    }

    /// Goes up when [`Budgets::allowance`] has something new to say.
    pub(super) fn changes(&self) -> watch::Receiver<u64> {
        self.changes.subscribe()
    }
}

fn kib(bytes: usize) -> u32 {
    u32::try_from(bytes.div_ceil(KIB)).unwrap_or(u32::MAX)
}

/// Whether there is an attempt left, without taking it.
fn left<K: Clone + Eq + std::hash::Hash>(
    buckets: &Buckets<K>,
    key: &K,
    now: Instant,
) -> Result<(), Duration> {
    buckets.take(key, now)?;
    buckets.give_back(key);
    Ok(())
}

#[cfg(test)]
#[path = "budgets_tests.rs"]
mod tests;
