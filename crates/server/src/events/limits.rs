//! How many event sockets are open, and how many of them ask the database at once.
//!
//! A connection gives its place back when it becomes a WebSocket (`serve.rs`), so sockets need a limit of
//! their own.

use std::time::Duration;

use zettel_api::{UserId, WorkspaceId};

use crate::app_error::AppError;
use crate::http::lines::{Line, Lines, Places};
use crate::http::{Share, Shares};

/// In all.
const TOTAL: usize = 1000;
/// For one account, however many browsers and programs it has.
const PER_ACCOUNT: usize = 40;
/// How many of one workspace ask the database at once.
pub(super) const LOADS_PER_WORKSPACE: usize = 2;
/// One change of access makes every socket of a workspace ask. The database has 20 connections, which
/// requests need as well.
const LOADS: Places = Places {
    in_all: 4,
    for_each: LOADS_PER_WORKSPACE,
};

/// What the open sockets are counted for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Counted {
    All,
    Account(UserId),
}

/// The limits for sockets. Clones share them.
#[derive(Debug, Clone)]
pub(crate) struct SocketLimits {
    open: Shares<Counted>,
    loads: Lines<WorkspaceId>,
}

impl Default for SocketLimits {
    fn default() -> Self {
        Self {
            open: Shares::default(),
            loads: Lines::new(LOADS),
        }
    }
}

impl SocketLimits {
    /// A place for one more socket of `user`, until it is dropped.
    pub(crate) fn place(&self, user: UserId) -> Result<Share<Counted>, AppError> {
        let wanted = vec![(Counted::All, TOTAL), (Counted::Account(user), PER_ACCOUNT)];
        self.open.take(wanted).ok_or(AppError::RateLimited {
            // Nobody knows when a tab is closed.
            wait: Duration::from_secs(30),
        })
    }

    /// Where the sockets of a workspace wait before they ask the database.
    pub(super) fn loads(&self, workspace: WorkspaceId) -> Line {
        self.loads.line(workspace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl SocketLimits {
        /// How many sockets have their turn to ask the database, in all workspaces together.
        pub(in crate::events) fn asking(&self) -> usize {
            self.loads.turns_taken()
        }

        /// How many of the `open` sockets, all of `workspace`, have their turn to ask or wait for one. A
        /// socket keeps its line for as long as it lives and takes another for each turn: a test that counts
        /// here sees nobody in line while nobody asks.
        pub(in crate::events) fn in_line(&self, workspace: WorkspaceId, open: usize) -> usize {
            self.loads.line(workspace).others() - open
        }
    }

    #[test]
    fn one_account_cannot_take_every_place() {
        let limits = SocketLimits::default();
        let ana = UserId::generate();
        let mut open: Vec<_> = (0..PER_ACCOUNT)
            .map(|_| limits.place(ana).unwrap())
            .collect();
        let refused = limits.place(ana);
        assert!(matches!(refused, Err(AppError::RateLimited { .. })));
        limits.place(UserId::generate()).unwrap();
        open.pop();
        limits.place(ana).unwrap();
    }

    #[test]
    fn there_is_an_end_for_all_accounts_together() {
        let limits = SocketLimits::default();
        let place = |_| limits.place(UserId::generate());
        let open: Vec<_> = (0..TOTAL).map(place).collect::<Result<_, _>>().unwrap();
        assert!(place(0).is_err());
        drop(open);
        assert!(place(0).is_ok());
    }
}
