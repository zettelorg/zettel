//! What one account, one workspace and one page may use of a server that others use as well.

use std::time::{Duration, Instant};

use tokio::sync::watch;
use zettel_api::{PageId, UserId, WorkspaceId};
use zettel_collab::Allowance;

use super::ledger::{Caps, Ledger, Load, Owner};
use crate::http::buckets::{Buckets, Rate};
use crate::http::lines::{Lines, Places};
use crate::http::{Share, Shares};

const KIB: usize = 1 << 10;
const MIB: usize = 1 << 20;

/// A workspace gets three quarters of what there is for all.
const fn most_of(all: usize) -> usize {
    all / 4 * 3
}

/// Sockets of pages.
const SOCKETS: usize = 4_000;
const SOCKETS_OF_ACCOUNT: usize = 64;
/// So many tabs with the same page.
const SOCKETS_OF_ACCOUNT_ON_PAGE: usize = 8;
/// A page in a room for everybody in the house.
pub(super) const SOCKETS_ON_PAGE: usize = 1_000;
/// Sockets that are opened only to say that there is no place.
const REFUSALS: usize = 200;
const REFUSALS_OF_ACCOUNT: usize = 8;

const ROOMS: usize = 2_000;
/// Rooms stay open for a while after the last person has left, so an account can have more than sockets.
const ROOMS_OF_ACCOUNT: usize = 256;

/// What rooms hold besides their documents: edits that are not saved, lost text, pages for people who
/// wait. An account can have half of its share on one page.
const HELD: Caps = Caps {
    in_all: 256 * MIB,
    workspace: most_of(256 * MIB),
    account: 16 * MIB,
};

/// The documents of open rooms, by the bytes that are stored. In memory a page of long lines takes five times
/// as much, and one of single letters sixteen times. So this is 0.5 to 1.5 GiB, and 2,000 pages of 48 KiB.
const DOCUMENTS: Caps = Caps {
    in_all: 96 * MIB,
    workspace: most_of(96 * MIB),
    account: 24 * MIB,
};

/// What waits for the clients of one account that do not read. Those of others wait for much the same frames,
/// so all of it together is counted in the rooms.
const UNREAD: Caps = Caps {
    in_all: usize::MAX,
    workspace: usize::MAX,
    account: 32 * MIB,
};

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

/// A change of access makes every socket of a workspace ask the database, which has 20 connections.
const LOOKS: Places = Places {
    in_all: 8,
    for_each: 4,
};
/// Sockets that read the log, or wait until a document has gone out. Each holds up to one MiB.
const CATCH_UPS: Places = Places {
    in_all: 64,
    for_each: 8,
};
/// Documents from [`LARGE_DOCUMENT`] on.
const LARGE_DOCUMENTS: Places = Places {
    in_all: 24,
    for_each: 2,
};
pub(super) const LARGE_DOCUMENT: usize = MIB;
/// How many people get a large document from the same room at once. Making it takes up to 100 ms, and whoever
/// types on that page waits meanwhile.
const DOCUMENTS_OF_PAGE: Places = Places {
    in_all: SOCKETS,
    for_each: 1,
};
/// Rooms that are being opened. After a restart that is all of them.
const OPENINGS: Places = Places {
    in_all: 8,
    for_each: 6,
};

/// Counts what waits for the clients of one account.
#[derive(Debug)]
pub(super) struct Unread {
    ledger: Ledger,
    user: UserId,
}

impl Unread {
    /// `None`: too much is waiting already.
    pub(super) fn take(&self, bytes: usize) -> Option<Load> {
        self.ledger.take(vec![Owner::Account(self.user)], bytes)
    }
}

/// Whom a socket or a room counts for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Counted {
    All,
    Workspace(WorkspaceId),
    Page(PageId),
    Account(UserId),
    AccountOnPage(UserId, PageId),
}

/// Whether there is a place for a socket.
#[derive(Debug)]
pub(super) enum Admission {
    Place(Share<Counted>),
    /// No, and the client can be told so on the socket.
    Full(Share<Counted>),
    /// Not even that.
    Crowded,
}

/// What is counted over time.
#[derive(Debug)]
struct OverTime {
    logged: Buckets<UserId>,
    repeated: Buckets<UserId>,
    faults: Buckets<UserId>,
    new_clients: Buckets<(UserId, PageId)>,
}

/// Every limit over more than one room.
#[derive(Debug)]
pub(super) struct Budgets {
    sockets: Shares<Counted>,
    refusals: Shares<Counted>,
    rooms: Shares<Counted>,
    pub(super) held: Ledger,
    pub(super) documents: Ledger,
    unread: Ledger,
    over_time: OverTime,
    /// Goes up when an account may do less than before, in all of its rooms.
    changes: watch::Sender<u64>,
    pub(super) looks: Lines<WorkspaceId>,
    pub(super) catch_ups: Lines<UserId>,
    pub(super) large_documents: Lines<UserId>,
    pub(super) documents_of_page: Lines<PageId>,
    pub(super) openings: Lines<WorkspaceId>,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            sockets: Shares::default(),
            refusals: Shares::default(),
            rooms: Shares::default(),
            held: Ledger::new(HELD),
            documents: Ledger::new(DOCUMENTS),
            unread: Ledger::new(UNREAD),
            over_time: OverTime {
                logged: Buckets::new(LOGGED),
                repeated: Buckets::new(REPEATED),
                faults: Buckets::new(FAULTS),
                new_clients: Buckets::new(NEW_CLIENTS),
            },
            changes: watch::Sender::new(0),
            looks: Lines::new(LOOKS),
            catch_ups: Lines::new(CATCH_UPS),
            large_documents: Lines::new(LARGE_DOCUMENTS),
            documents_of_page: Lines::new(DOCUMENTS_OF_PAGE),
            openings: Lines::new(OPENINGS),
        }
    }
}

impl Budgets {
    pub(super) fn admit(&self, workspace: WorkspaceId, page: PageId, user: UserId) -> Admission {
        let wanted = vec![
            (Counted::All, SOCKETS),
            (Counted::Workspace(workspace), most_of(SOCKETS)),
            (Counted::Page(page), SOCKETS_ON_PAGE),
            (Counted::Account(user), SOCKETS_OF_ACCOUNT),
            (
                Counted::AccountOnPage(user, page),
                SOCKETS_OF_ACCOUNT_ON_PAGE,
            ),
        ];
        if let Some(place) = self.sockets.take(wanted) {
            return Admission::Place(place);
        }
        let wanted = vec![
            (Counted::All, REFUSALS),
            (Counted::Account(user), REFUSALS_OF_ACCOUNT),
        ];
        let refusal = self.refusals.take(wanted);
        refusal.map_or(Admission::Crowded, Admission::Full)
    }

    /// A place for one more room, which `user` opens. Rooms that the server opens itself count for nobody.
    pub(super) fn room(
        &self,
        workspace: WorkspaceId,
        user: Option<UserId>,
    ) -> Option<Share<Counted>> {
        let mut wanted = vec![
            (Counted::All, ROOMS),
            (Counted::Workspace(workspace), most_of(ROOMS)),
        ];
        wanted.extend(user.map(|user| (Counted::Account(user), ROOMS_OF_ACCOUNT)));
        self.rooms.take(wanted)
    }

    /// For the document of a room, if there is room for that much more.
    pub(super) fn document(
        &self,
        workspace: WorkspaceId,
        user: Option<UserId>,
        bytes: usize,
    ) -> Option<Load> {
        let mut owners = vec![Owner::All, Owner::Workspace(workspace)];
        owners.extend(user.map(Owner::Account));
        self.documents.take(owners, bytes)
    }

    /// Whether rooms that nobody is in should go sooner than usual.
    pub(super) fn is_crowded(&self) -> bool {
        self.documents.taken(Owner::All) > DOCUMENTS.in_all / 2
    }

    /// For a frame on its way to a room. `None`: this account, or everybody in this workspace, has too much
    /// that is not saved.
    pub(super) fn frame(&self, workspace: WorkspaceId, user: UserId, bytes: usize) -> Option<Load> {
        let owners = vec![
            Owner::All,
            Owner::Workspace(workspace),
            Owner::Account(user),
        ];
        self.held.take(owners, bytes)
    }

    /// For the sockets of an account: each frame that waits there counts.
    pub(super) fn unread(&self, user: UserId) -> Unread {
        Unread {
            ledger: self.unread.clone(),
            user,
        }
    }

    /// For all that a room holds.
    pub(super) fn room_load(&self, workspace: WorkspaceId) -> Load {
        self.held
            .weigh(vec![Owner::All, Owner::Workspace(workspace)])
    }

    /// For what a room holds because of one account.
    pub(super) fn account_load(&self, user: UserId) -> Load {
        self.held.weigh(vec![Owner::Account(user)])
    }

    /// Counts what an account adds to a log. `false`: it was too much.
    pub(super) fn log(&self, user: UserId, kib: u32, now: Instant) -> bool {
        self.over_time.logged.take_many(&user, kib, now).is_ok()
    }

    /// The same for about so many bytes, or how long it takes until there is room for them again.
    pub(super) fn store(&self, user: UserId, bytes: usize, now: Instant) -> Result<(), Duration> {
        let kib = u32::try_from(bytes.div_ceil(KIB)).unwrap_or(u32::MAX);
        self.over_time.logged.take_many(&user, kib, now)
    }

    /// Counts what an account made the server do for nothing. `false`: it was too much.
    pub(super) fn repeat(&self, user: UserId, bytes: usize, now: Instant) -> bool {
        let kib = u32::try_from(bytes.div_ceil(KIB)).unwrap_or(u32::MAX);
        let repeated = &self.over_time.repeated;
        repeated.take_many(&user, kib, now).is_ok()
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
