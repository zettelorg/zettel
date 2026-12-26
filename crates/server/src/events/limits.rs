//! How many event sockets are open, and how many of them ask the database at once.
//!
//! A connection gives its place back when it becomes a WebSocket (`serve.rs`), so sockets need a limit of
//! their own.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;

use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};
use zettel_api::{UserId, WorkspaceId};

use crate::app_error::AppError;
use crate::http::{Share, Shares};

/// In all.
const TOTAL: usize = 1000;
/// For one account, however many browsers and programs it has.
const PER_ACCOUNT: usize = 40;
/// How many ask the database at once: one change of access makes every socket of a workspace ask. The
/// database has 20 connections, which requests need as well.
const LOADS: usize = 4;
/// How many of one workspace, so that a large one does not make the others wait.
pub(super) const LOADS_PER_WORKSPACE: usize = 2;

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
    /// For each workspace with an open socket, which keeps it alive.
    by_workspace: Arc<Mutex<HashMap<WorkspaceId, Weak<Semaphore>>>>,
}

/// Where the sockets of one workspace wait before they ask the database.
#[derive(Debug, Clone)]
pub(super) struct Loads {
    of_workspace: Arc<Semaphore>,
    of_all: Arc<Semaphore>,
}

/// The right to ask, until it is dropped.
#[derive(Debug)]
pub(super) struct Turn {
    _of_all: OwnedSemaphorePermit,
    _of_workspace: OwnedSemaphorePermit,
}

impl Loads {
    /// Waits for a turn. Fails never: nobody closes the semaphores.
    pub(super) async fn turn(self) -> Result<Turn, AcquireError> {
        // In this order, so that those who wait here take no place from other workspaces.
        let of_workspace = self.of_workspace.acquire_owned().await?;
        Ok(Turn {
            _of_all: self.of_all.acquire_owned().await?,
            _of_workspace: of_workspace,
        })
    }
}

impl Default for SocketLimits {
    fn default() -> Self {
        Self {
            open: Shares::default(),
            loads: Arc::new(Semaphore::new(LOADS)),
            by_workspace: Arc::default(),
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

    pub(super) fn loads(&self, workspace: WorkspaceId) -> Loads {
        let mut known = self
            .by_workspace
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let of_workspace = known.get(&workspace).and_then(Weak::upgrade);
        let of_workspace = of_workspace.unwrap_or_else(|| {
            known.retain(|_, loads| loads.strong_count() > 0);
            let new = Arc::new(Semaphore::new(LOADS_PER_WORKSPACE));
            known.insert(workspace, Arc::downgrade(&new));
            new
        });
        Loads {
            of_workspace,
            of_all: Arc::clone(&self.loads),
        }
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

    #[tokio::test]
    async fn a_busy_workspace_does_not_make_another_one_wait() {
        let limits = SocketLimits::default();
        let (busy, other) = (WorkspaceId::generate(), WorkspaceId::generate());
        let mut turns = Vec::new();
        for _ in 0..LOADS_PER_WORKSPACE {
            turns.push(limits.loads(busy).turn().await.unwrap());
        }
        let a_moment = Duration::from_millis(50);
        let next = tokio::time::timeout(a_moment, limits.loads(busy).turn());
        assert!(next.await.is_err(), "it did not wait");
        let turn = tokio::time::timeout(a_moment, limits.loads(other).turn());
        turn.await.unwrap().unwrap();
        turns.pop();
        limits.loads(busy).turn().await.unwrap();
        // Nobody is remembered for nothing.
        drop(turns);
        let _loads = limits.loads(WorkspaceId::generate());
        assert_eq!(limits.by_workspace.lock().unwrap().len(), 1);
    }

    #[tokio::test]
    async fn all_workspaces_together_leave_connections_for_requests() {
        let limits = SocketLimits::default();
        let mut turns = Vec::new();
        for _ in 0..LOADS {
            turns.push(limits.loads(WorkspaceId::generate()).turn().await.unwrap());
        }
        let a_moment = Duration::from_millis(50);
        let another = WorkspaceId::generate();
        let next = tokio::time::timeout(a_moment, limits.loads(another).turn());
        assert!(next.await.is_err(), "it did not wait");
        turns.pop();
        limits.loads(another).turn().await.unwrap();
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
