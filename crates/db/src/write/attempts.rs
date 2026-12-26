//! Trying a write again.

use std::time::Duration;

use tokio::time::Instant;

use super::commit::LIMIT_BEFORE_COMMIT;
use crate::DbError;

/// How much of [`LIMIT_BEFORE_COMMIT`] has to be left for another attempt. With less it would most likely do
/// its work only to be undone.
const LEAST_FOR_ANOTHER: Duration = Duration::from_secs(2);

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

/// Runs `attempt`, a whole transaction, again when Postgres undid it to resolve a deadlock.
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
        for _ in 0..2 {
            match attempt().await {
                Err(error) if error.is_retryable() && began.elapsed() < last_start => {
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                outcome => return outcome,
            }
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

    use super::super::tests::{scope, world};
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
        assert_eq!(began.len(), 3);
        assert_eq!(began, [began[0]; 3]);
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
        for (limit, attempts) in [(LEAST_FOR_ANOTHER, 1), (plenty, 3)] {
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
}
