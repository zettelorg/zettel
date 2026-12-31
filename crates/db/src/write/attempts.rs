//! Trying a write again.

use std::hash::{BuildHasher as _, RandomState};
use std::time::Duration;

use tokio::time::Instant;

use super::commit::LIMIT_BEFORE_COMMIT;
use crate::DbError;

/// How much of [`LIMIT_BEFORE_COMMIT`] has to be left for another attempt. With less it would most likely do
/// its work only to be undone.
const LEAST_FOR_ANOTHER: Duration = Duration::from_secs(2);

/// How often a write is tried at most. A statement that brings Postgres down would do it as often.
pub(super) const MOST_ATTEMPTS: u32 = 4;

/// Between two attempts. Each time four times as long, and nobody waits exactly as long as somebody else: those who
/// lost their connection together would meet again.
const FIRST_PAUSE: Duration = Duration::from_millis(50);
const LONGEST_PAUSE: Duration = Duration::from_secs(1);

fn pause_after(attempt: u32) -> Duration {
    let pause = FIRST_PAUSE * 4_u32.saturating_pow(attempt);
    let more = RandomState::new().hash_one(attempt) % 512;
    let more = u32::try_from(more).unwrap_or_default();
    LONGEST_PAUSE.min(pause * (1024 + more) / 1024)
}

tokio::task_local! {
    /// When the first attempt of a [`retry`] began. A transaction that is opened outside of one has no
    /// attempts before it, and neither has one that a task of its own opens.
    static FIRST_ATTEMPT: Instant;
}

/// When the wait for a transaction that is opened now began.
pub(super) fn began() -> Instant {
    FIRST_ATTEMPT
        .try_with(|began| *began)
        .unwrap_or_else(|_outside| Instant::now())
}

/// Runs `attempt`, a whole transaction, again when it is certain that nothing of it was stored and that it can
/// succeed now: Postgres undid it to resolve a deadlock, or its connection was lost before its `COMMIT`. A `COMMIT` that
/// was lost is another error (`Open::commit`) and ends this, and so does a wait that was as long as it may be.
///
/// So `attempt` stores nothing but by such a transaction, or what may be stored twice.
///
/// All attempts together have the time of one, so [`WRITE_LIMIT`](super::WRITE_LIMIT) holds for the whole. When too little of it
/// is left for another, the last failure is the answer: it is known then that nothing was stored.
pub(crate) async fn retry<T, F, Fut>(attempt: F) -> Result<T, DbError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, DbError>>,
{
    retry_within(LIMIT_BEFORE_COMMIT, attempt).await
}

/// `limit` is how long after the first attempt began the last one has to come to its `COMMIT`.
async fn retry_within<T, F, Fut>(limit: Duration, mut attempt: F) -> Result<T, DbError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<T, DbError>>,
{
    let began = began();
    let last_start = limit.saturating_sub(LEAST_FOR_ANOTHER);
    let attempts = async {
        for number in 0..MOST_ATTEMPTS - 1 {
            let error = match attempt().await {
                Err(error) if error.is_retryable() || error.is_lost_connection() => error,
                outcome => return outcome,
            };
            let pause = pause_after(number);
            if began.elapsed() + pause >= last_start {
                return Err(error);
            }
            tracing::debug!(?error, "a write is tried again");
            tokio::time::sleep(pause).await;
        }
        attempt().await
    };
    FIRST_ATTEMPT.scope(began, attempts).await
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU32, Ordering};

    use anyhow::Result;
    use sqlx::PgConnection;
    use zettel_test_support::TestDb;

    use super::super::tests::{mark, marked, next, scope, workspace_name, world};
    use super::*;
    use crate::Db;
    use crate::once::Unnamed;

    /// Fails as Postgres does when it undoes a transaction to resolve a deadlock.
    async fn deadlock(conn: &mut PgConnection) -> Result<(), DbError> {
        sqlx::query("DO $$ BEGIN RAISE EXCEPTION 'x' USING ERRCODE = '40P01'; END $$")
            .execute(conn)
            .await?;
        Ok(())
    }

    /// So the attempts together have as long as one: what `Open::check` measures does not begin anew.
    #[tokio::test]
    async fn every_attempt_counts_from_the_first_one() -> Result<()> {
        let (test_db, world, db) = world().await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let began = Mutex::new(Vec::new());
        let gave_up: Result<(), DbError> = retry(|| async {
            // A write in a workspace waits for its turn before it opens anything, and the others do not.
            let mut tx = db.write_in(&owner).await?;
            began.lock().unwrap().push(tx.locked.open.began);
            deadlock(tx.conn()).await?;
            tx.commit().await
        })
        .await;
        assert!(gave_up.is_err_and(|error| error.is_retryable()));
        let elsewhere: Result<Instant, DbError> = retry(|| async {
            let tx = db.write(Unnamed::Machine).await?;
            Ok(tx.open.began)
        })
        .await;
        let began = began.into_inner()?;
        assert_eq!(began, [began[0]; MOST_ATTEMPTS as usize]);
        // The next write has a clock of its own, whoever makes it.
        assert!(elsewhere? > began[0]);
        test_db.close().await
    }

    /// Whoever waits for a write is gone after `WRITE_LIMIT`, and must have its answer by then.
    #[tokio::test]
    async fn nothing_is_tried_again_when_there_is_too_little_time_for_it() -> Result<()> {
        let test_db = TestDb::new().await?;
        let db = Db::from_pool(test_db.pool().clone());
        let plenty = LEAST_FOR_ANOTHER + Duration::from_secs(60);
        for (limit, attempts) in [(LEAST_FOR_ANOTHER, 1), (plenty, MOST_ATTEMPTS)] {
            let tries = AtomicU32::new(0);
            let gave_up: Result<(), DbError> = retry_within(limit, || async {
                tries.fetch_add(1, Ordering::SeqCst);
                deadlock(db.write(Unnamed::Machine).await?.conn()).await
            })
            .await;
            // What Postgres said, so that whoever asked may try it again.
            assert!(gave_up.is_err_and(|error| error.is_retryable()));
            assert_eq!(tries.load(Ordering::SeqCst), attempts, "{limit:?}");
        }
        test_db.close().await
    }

    #[test]
    fn each_pause_is_longer_and_none_is_very_long() {
        for _ in 0..100 {
            let pauses = [0, 1, 2, 9].map(pause_after);
            assert!(pauses[0] >= FIRST_PAUSE, "{pauses:?}");
            assert!(pauses.is_sorted(), "{pauses:?}");
            assert_eq!(pauses[3], LONGEST_PAUSE);
        }
    }

    /// Postgres ends the session, as when it is stopped. The rename and its announcement come once.
    #[tokio::test]
    async fn a_write_that_loses_its_connection_before_its_commit_is_made_once() -> Result<()> {
        let (test_db, world, db) = world().await?;
        let owner = scope(&db, &world.a.owner, world.a.id).await?;
        let mut signals = db.signals();
        let tries = AtomicU32::new(0);
        let written: Result<(), DbError> = retry(|| async {
            let mut tx = db.write_in(&owner).await?;
            sqlx::query("UPDATE workspaces SET name = name || '!' WHERE id = $1")
                .bind(world.a.id.0)
                .execute(tx.conn())
                .await?;
            tx.signal(mark(1));
            if tries.fetch_add(1, Ordering::SeqCst) == 0 {
                sqlx::query("SELECT pg_terminate_backend(pg_backend_pid())")
                    .execute(tx.conn())
                    .await?;
            }
            tx.commit().await
        })
        .await;
        written?;
        assert_eq!(tries.load(Ordering::SeqCst), 2);
        assert_eq!(workspace_name(&db, world.a.id).await?, "Workspace a!");
        assert_eq!(next(&mut signals).await?, marked(world.a.id, 1));
        assert!(signals.try_recv().is_err(), "it was announced twice");
        test_db.close().await
    }

    /// Nobody knows whether it is there, and whoever waited for a connection has waited long enough.
    #[tokio::test]
    async fn neither_a_lost_commit_nor_a_wait_that_was_too_long_is_tried_again() {
        for error in [
            || DbError::OutcomeUnknown(sqlx::Error::from(std::io::Error::other("lost")).into()),
            || sqlx::Error::PoolTimedOut.into(),
            || sqlx::Error::PoolClosed.into(),
        ] {
            let tries = AtomicU32::new(0);
            let gave_up: Result<(), DbError> = retry(|| async {
                tries.fetch_add(1, Ordering::SeqCst);
                Err(error())
            })
            .await;
            assert!(gave_up.is_err());
            assert_eq!(tries.load(Ordering::SeqCst), 1);
        }
    }
}
