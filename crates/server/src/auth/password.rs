//! Hashing passwords with argon2id, which is slow and takes 19 MiB on purpose. So only a few are
//! hashed at a time, and only so many wait: a flood of sign-ins gets refused instead of using up
//! the server's memory and threads.

use std::sync::Arc;

use password_auth::VerifyError;
use tokio::sync::Semaphore;
use zettel_api::{NewPassword, PasswordInput};

const RUNNING: usize = 2;
const WAITING: usize = 32;

/// What is checked for an account that does not exist, so that the answer takes as long as for one
/// that does. Nobody knows a password for it, and none would be accepted.
const NOBODY: &str = "$argon2id$v=19$m=19456,t=2,p=1$CqAUGoKYSuwG5rdRNN2SVw$\
                      W/rP5yJoPSpckMJttwa5ZoB+G0h36tAksHNtbk8iEMY";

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
        Self {
            places: Arc::new(Semaphore::new(RUNNING + WAITING)),
            workers: Arc::new(Semaphore::new(RUNNING)),
        }
    }
}

impl PasswordHasher {
    /// A new hash of `password`, to store.
    ///
    /// # Errors
    ///
    /// [`HashError::Busy`] if too many are waiting.
    pub async fn hash(&self, password: NewPassword) -> Result<String, HashError> {
        self.queue(move || password_auth::generate_hash(password.expose()))
            .await
    }

    /// Checks `password` against the stored `hash`, and returns that hash if it matches. Pass
    /// `None` for an account that does not exist, is disabled or has no password: the answer is
    /// always `None` then, and takes as long as any other.
    ///
    /// # Errors
    ///
    /// [`HashError::Busy`] if too many are waiting, [`HashError::Failed`] if `hash` is not one.
    pub async fn verify(
        &self,
        password: PasswordInput,
        hash: Option<String>,
    ) -> Result<Option<String>, HashError> {
        self.queue(move || {
            let checked = hash.as_deref().unwrap_or(NOBODY);
            match password_auth::verify_password(password.expose(), checked) {
                Ok(()) => Ok(hash),
                Err(VerifyError::PasswordInvalid) => Ok(None),
                Err(error @ VerifyError::Parse(_)) => Err(HashError::Failed(error.into())),
            }
        })
        .await?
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
    use std::time::Duration;

    use tokio::task::JoinSet;

    use super::*;

    fn typed(password: &str) -> PasswordInput {
        PasswordInput::try_from(password.to_owned()).unwrap()
    }

    #[tokio::test]
    async fn only_the_right_password_gives_the_hash_back() {
        let hasher = PasswordHasher::default();
        let password = NewPassword::try_from("correct horse".to_owned()).unwrap();
        let hash = hasher.hash(password).await.unwrap();
        assert!(hash.starts_with("$argon2id$"), "{hash}");
        let check = |password, hash| hasher.verify(typed(password), hash);
        assert_eq!(
            check("correct horse", Some(hash.clone())).await.unwrap(),
            Some(hash.clone())
        );
        assert_eq!(check("wrong horse", Some(hash)).await.unwrap(), None);
        assert_eq!(check("correct horse", None).await.unwrap(), None);
        let broken = check("x", Some("not a hash".to_owned())).await;
        assert!(matches!(broken, Err(HashError::Failed(_))), "{broken:?}");
    }

    /// If the defaults change, an unknown account would again answer faster or slower than a real
    /// one: make a new constant then.
    #[test]
    fn checking_nobody_costs_as_much_as_checking_somebody() {
        assert_eq!(password_auth::is_hash_obsolete(NOBODY).ok(), Some(false));
        let checked = password_auth::verify_password("", NOBODY);
        assert!(matches!(checked, Err(VerifyError::PasswordInvalid)));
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
        while hasher.places.available_permits() > 0 || hasher.workers.available_permits() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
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
        while hasher.places.available_permits() > 0 {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        jobs.shutdown().await;
        drop(all);
        assert_eq!(hasher.places.available_permits(), RUNNING + WAITING);
    }
}
