//! A queue for hashing passwords, which is slow and takes 19 MiB on purpose. So only a few are
//! hashed at a time, and only so many wait: a flood of sign-ins gets refused instead of using up
//! the server's memory and threads.

use std::sync::Arc;

use tokio::sync::Semaphore;
use zettel_api::{NewPassword, PasswordInput};
use zettel_db::{PasswordHash, VerifiedPassword};

/// How many passwords are hashed at a time, and how many more may wait for their turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HashingRoom {
    pub running: usize,
    pub waiting: usize,
}

impl HashingRoom {
    /// What the server uses.
    pub const DEFAULT: Self = Self {
        running: 2,
        waiting: 32,
    };
}

/// Hashes and checks passwords. Clones share one queue.
#[derive(Debug, Clone)]
pub struct PasswordHasher {
    /// A place in the queue, or at work.
    places: Arc<Semaphore>,
    workers: Arc<Semaphore>,
}

/// Why a password was neither hashed nor checked.
#[derive(Debug, thiserror::Error)]
pub enum HashError {
    /// Too many are waiting already.
    #[error("too many passwords are being checked")]
    Busy,
    #[error("hashing a password failed")]
    Failed(#[source] anyhow::Error),
}

impl Default for PasswordHasher {
    fn default() -> Self {
        Self::new(HashingRoom::DEFAULT)
    }
}

impl PasswordHasher {
    #[must_use]
    pub fn new(room: HashingRoom) -> Self {
        Self {
            places: Arc::new(Semaphore::new(room.running + room.waiting)),
            workers: Arc::new(Semaphore::new(room.running)),
        }
    }

    /// Hashes a new password.
    ///
    /// # Errors
    ///
    /// [`HashError::Busy`] if too many are waiting.
    pub async fn hash(&self, password: NewPassword) -> Result<PasswordHash, HashError> {
        self.queue(move || PasswordHash::of(&password)).await
    }

    /// Checks `password` against the stored `hash`. Pass `None` for an account that does not exist,
    /// is disabled or has no password: the answer is always `None` then, and takes as long as any
    /// other.
    ///
    /// # Errors
    ///
    /// [`HashError::Busy`] if too many are waiting.
    pub async fn verify(
        &self,
        password: PasswordInput,
        hash: Option<PasswordHash>,
    ) -> Result<Option<VerifiedPassword>, HashError> {
        self.queue(move || match hash {
            Some(hash) => hash.verify(&password),
            None => {
                let _ = PasswordHash::nobody().verify(&password);
                None
            }
        })
        .await
    }

    /// Runs `work` on a thread where it may block, once it is its turn. Someone who stops waiting
    /// gives up their place, but work that has begun keeps it until it is done.
    async fn queue<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, HashError> {
        let place = Arc::clone(&self.places)
            .try_acquire_owned()
            .map_err(|_full| HashError::Busy)?;
        let worker = Arc::clone(&self.workers)
            .acquire_owned()
            .await
            .map_err(|closed| HashError::Failed(closed.into()))?;
        tokio::task::spawn_blocking(move || {
            let _held = (place, worker);
            work()
        })
        .await
        .map_err(|panicked| HashError::Failed(panicked.into()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use tokio::task::JoinSet;

    use super::*;

    const RUNNING: usize = HashingRoom::DEFAULT.running;
    const WAITING: usize = HashingRoom::DEFAULT.waiting;

    fn typed(password: &str) -> PasswordInput {
        PasswordInput::try_from(password.to_owned()).unwrap()
    }

    #[tokio::test]
    async fn an_unknown_account_is_never_verified() {
        let hasher = PasswordHasher::default();
        let password = NewPassword::try_from("correct horse".to_owned()).unwrap();
        let hash = hasher.hash(password).await.unwrap();
        let check = |password, hash| hasher.verify(typed(password), hash);
        assert!(
            check("correct horse", Some(hash.clone()))
                .await
                .unwrap()
                .is_some()
        );
        assert_eq!(check("wrong horse", Some(hash)).await.unwrap(), None);
        assert_eq!(check("correct horse", None).await.unwrap(), None);
    }

    #[tokio::test]
    async fn the_33rd_that_waits_is_refused() {
        let hasher = PasswordHasher::default();
        let (release, blocked) = mpsc::sync_channel::<()>(0);
        let blocked = Arc::new(std::sync::Mutex::new(blocked));
        let mut jobs = JoinSet::new();
        for _ in 0..RUNNING + WAITING {
            let (hasher, blocked) = (hasher.clone(), Arc::clone(&blocked));
            jobs.spawn(async move {
                let work = move || blocked.lock().unwrap().recv().is_err();
                hasher.queue(work).await
            });
        }
        zettel_test_support::until("every place is taken", async || {
            Ok(hasher.places.available_permits() == 0 && hasher.workers.available_permits() == 0)
        })
        .await
        .unwrap();
        let refused = hasher.queue(|| ()).await;
        assert!(matches!(refused, Err(HashError::Busy)), "{refused:?}");

        // All of them finish, and there is room again.
        drop(release);
        while let Some(done) = jobs.join_next().await {
            done.unwrap().unwrap();
        }
        hasher.queue(|| ()).await.unwrap();
    }

    #[tokio::test]
    async fn someone_who_stops_waiting_gives_up_their_place() {
        let hasher = PasswordHasher::default();
        let all = hasher.workers.clone().acquire_many_owned(2).await.unwrap();
        let mut jobs = JoinSet::new();
        for _ in 0..RUNNING + WAITING {
            let hasher = hasher.clone();
            jobs.spawn(async move { hasher.queue(|| ()).await });
        }
        zettel_test_support::until("every place is taken", async || {
            Ok(hasher.places.available_permits() == 0)
        })
        .await
        .unwrap();
        jobs.shutdown().await;
        drop(all);
        assert_eq!(hasher.places.available_permits(), RUNNING + WAITING);
    }
}
