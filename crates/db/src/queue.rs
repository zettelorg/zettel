//! Whose turn it is to write in a workspace.
//!
//! Postgres would make writers wait for each other as well, by the lock on the workspace's row. But
//! a writer that waits there holds a connection, so one blocked workspace would use up the pool and
//! stop everybody. Here they wait without one.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::sync::OwnedMutexGuard;
use zettel_api::WorkspaceId;

use crate::DbError;

/// How long a writer waits for the ones before it.
const PATIENCE: Duration = Duration::from_secs(5);

type Locks = HashMap<WorkspaceId, Arc<tokio::sync::Mutex<()>>>;

/// One lock per workspace that somebody writes in, or waits to.
#[derive(Debug, Clone, Default)]
pub(crate) struct Queue {
    locks: Arc<Mutex<Locks>>,
}

/// The right to write in one workspace. Whoever holds it until their change is announced also keeps
/// the announcements in the order of the commits.
#[derive(Debug)]
pub(crate) struct Turn {
    // Dropped in this order: the place must be the last to let go of the lock.
    _guard: OwnedMutexGuard<()>,
    _place: Place,
}

/// Somebody who writes or waits. The last one to leave takes the lock out of the map, so it holds no
/// more locks than there are requests.
#[derive(Debug)]
struct Place {
    queue: Queue,
    workspace: WorkspaceId,
    lock: Arc<tokio::sync::Mutex<()>>,
}

impl Queue {
    /// Waits for everyone who came before, in the order they came.
    pub(crate) async fn turn(&self, workspace: WorkspaceId) -> Result<Turn, DbError> {
        let place = self.place(workspace);
        let lock = Arc::clone(&place.lock).lock_owned();
        let guard = tokio::time::timeout(PATIENCE, lock)
            .await
            .map_err(|elapsed| {
                let error = anyhow::Error::from(elapsed);
                DbError::Unavailable(error.context("waiting to write in a workspace"))
            })?;
        Ok(Turn {
            _guard: guard,
            _place: place,
        })
    }

    fn place(&self, workspace: WorkspaceId) -> Place {
        let lock = Arc::clone(self.locks().entry(workspace).or_default());
        Place {
            queue: self.clone(),
            workspace,
            lock,
        }
    }

    fn locks(&self) -> MutexGuard<'_, Locks> {
        self.locks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
impl Queue {
    /// How many write in a workspace or wait to, for a test that waits until somebody has come.
    pub(crate) fn places(&self, workspace: WorkspaceId) -> usize {
        let locks = self.locks();
        // The map has one of its own. Everybody else has two: that of their place, and that of the guard or of
        // the wait for it.
        locks
            .get(&workspace)
            .map_or(0, |lock| (Arc::strong_count(lock) - 1) / 2)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut locks = self.queue.locks();
        // The map's own and this one. A newcomer would have to get past `locks` first.
        if Arc::strong_count(&self.lock) == 2 {
            locks.remove(&self.workspace);
        }
    }
}

#[cfg(test)]
mod tests {
    use tokio::task::JoinSet;

    use super::*;

    #[tokio::test]
    async fn writers_take_turns_and_workspaces_do_not_wait_for_each_other() {
        let queue = Queue::default();
        let (a, b) = (WorkspaceId::generate(), WorkspaceId::generate());
        let first = queue.turn(a).await.unwrap();
        let mut waiting = JoinSet::new();
        for _ in 0..3 {
            let queue = queue.clone();
            waiting.spawn(async move { queue.turn(a).await.map(drop) });
        }
        drop(queue.turn(b).await.unwrap());
        tokio::task::yield_now().await;
        assert!(waiting.try_join_next().is_none(), "they did not wait");
        drop(first);
        while let Some(done) = waiting.join_next().await {
            done.unwrap().unwrap();
        }
        assert!(queue.locks().is_empty(), "every lock is gone again");
    }

    #[tokio::test]
    async fn whoever_writes_and_whoever_waits_has_one_place() {
        let queue = Queue::default();
        let a = WorkspaceId::generate();
        assert_eq!(queue.places(a), 0);
        let first = queue.turn(a).await.unwrap();
        assert_eq!(queue.places(a), 1);
        let mut waiting = JoinSet::new();
        waiting.spawn({
            let queue = queue.clone();
            async move { queue.turn(a).await.map(drop) }
        });
        while queue.places(a) < 2 {
            tokio::task::yield_now().await;
        }
        assert!(waiting.try_join_next().is_none(), "it did not wait");
        drop(first);
        waiting.join_next().await.unwrap().unwrap().unwrap();
        assert_eq!(queue.places(a), 0);
    }

    #[tokio::test]
    async fn a_waiter_that_goes_away_leaves_nothing_behind() {
        let queue = Queue::default();
        let a = WorkspaceId::generate();
        let first = queue.turn(a).await.unwrap();
        let mut waiting = JoinSet::new();
        waiting.spawn({
            let queue = queue.clone();
            async move { queue.turn(a).await.map(drop) }
        });
        while queue.locks()[&a].try_lock().is_ok() || Arc::strong_count(&queue.locks()[&a]) < 4 {
            tokio::task::yield_now().await;
        }
        waiting.shutdown().await;
        assert_eq!(queue.locks().len(), 1, "the first one still writes");
        drop(first);
        assert!(queue.locks().is_empty());
        drop(queue.turn(a).await.unwrap());
        assert!(queue.locks().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn waiting_ends_as_unavailable() {
        let queue = Queue::default();
        let a = WorkspaceId::generate();
        let first = queue.turn(a).await.unwrap();
        let refused = queue.turn(a).await;
        assert!(
            matches!(refused, Err(DbError::Unavailable(_))),
            "{refused:?}"
        );
        drop(first);
        assert!(queue.locks().is_empty());
    }
}
