//! How many event sockets are open, and how many of them ask the database at once.
//!
//! A connection gives its place back when it becomes a WebSocket (`serve.rs`), so sockets need a limit of
//! their own.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Semaphore;
use zettel_api::UserId;

use crate::app_error::AppError;
use crate::http::{Share, Shares};

/// In all.
const TOTAL: usize = 1000;
/// For one account, however many browsers and programs it has.
const PER_ACCOUNT: usize = 40;
/// How many ask the database at once. It has 20 connections, which requests need as well.
const LOADS: usize = 4;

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
    loads: Arc<Semaphore>,
}

impl Default for SocketLimits {
    fn default() -> Self {
        Self {
            open: Shares::default(),
            loads: Arc::new(Semaphore::new(LOADS)),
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

    pub(crate) fn loads(&self) -> Arc<Semaphore> {
        Arc::clone(&self.loads)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
