//! How long whoever works in the background waits for the database.
//!
//! Postgres gives up a statement that takes too long. But if its machine is gone, or a cable is, nobody is there to say
//! so: the operating system goes on waiting for a quarter of an hour, and if it had sent the question already, for ever.
//! A request is given up by whoever answers it. Work that nobody waits for would stand still until the server is started
//! again, so each step of it has an end of its own here.

use std::time::Duration;

use futures_util::{FutureExt as _, TryFutureExt as _};

use crate::DbError;
use crate::connect::STATEMENT_LIMIT;
use crate::write::WRITE_LIMIT;

/// How long one step may take: one statement, or one change with all that belongs to it. Longer than Postgres lets a
/// statement run and than a change may take, so nothing is given up here that somebody else would have ended.
const LIMIT: Duration = Duration::from_secs(if cfg!(test) { 5 } else { 40 });
const _: () = assert!(cfg!(test) || LIMIT.as_secs() > STATEMENT_LIMIT.as_secs());
const _: () = assert!(cfg!(test) || LIMIT.as_secs() > WRITE_LIMIT.as_secs());

/// Gives a step up that takes too long, and undoes it. The pool then closes the connection if that is silent. What has
/// several steps does this for each by itself, says so, and is called without it.
///
/// # Errors
///
/// Fails if the step does, and as [`DbError::Unavailable`] if it takes too long.
pub fn in_time<T>(
    step: impl Future<Output = Result<T, DbError>>,
) -> impl Future<Output = Result<T, DbError>> {
    // An `async fn` has room for what it is given twice, and steps are within steps: so this is none.
    tokio::time::timeout(LIMIT, step).map(|done| {
        done.unwrap_or_else(|late| {
            let late = anyhow::Error::from(late);
            Err(DbError::Unavailable(
                late.context("the database took too long"),
            ))
        })
    })
}

/// The same for one statement of several that belong to a step.
pub(crate) fn statement<T>(
    statement: impl Future<Output = Result<T, sqlx::Error>>,
) -> impl Future<Output = Result<T, DbError>> {
    in_time(statement.map_err(DbError::from))
}

#[cfg(test)]
mod tests {
    use std::future::pending;

    use anyhow::Result;
    use zettel_test_support::{Proxy, TestDb};

    use super::*;
    use crate::Db;
    use crate::connect::connect;

    #[tokio::test(start_paused = true)]
    async fn a_step_that_never_ends_is_given_up() {
        let never = in_time(pending::<Result<(), DbError>>()).await;
        assert!(matches!(never, Err(DbError::Unavailable(_))), "{never:?}");
        let done = in_time(async { Ok::<_, DbError>(7) }).await;
        assert_eq!(done.unwrap(), 7);
    }

    /// If it took twice the room of its step, a few of them within each other would be more than the stack of a thread has.
    #[tokio::test]
    async fn a_step_takes_little_more_room_than_what_it_does() {
        let large = || async {
            let room = [0_u8; 10_000];
            tokio::task::yield_now().await;
            Ok::<_, sqlx::Error>(room.len())
        };
        let size = size_of_val(&large());
        assert!(size > 10_000, "{size}");
        let within = in_time(statement(large()));
        let more = size_of_val(&within) - size;
        assert!(more < 1_000, "{more}");
        assert_eq!(within.await.unwrap(), 10_000);
    }

    /// The machine of the database is gone in the middle of a statement, which was sent and is never answered.
    #[tokio::test]
    async fn the_next_step_goes_on_over_another_connection() -> Result<()> {
        let test_db = TestDb::new().await?;
        let proxy = Proxy::start(&test_db).await?;
        let db = Db::from_pool(connect(proxy.options(), 1).await?);
        test_db.shut_door().await?;
        let held = statement(sqlx::query("SELECT wait_at_door()").execute(&db.pool));
        let silenced = async {
            test_db.until_at_door(1).await?;
            proxy.silence();
            test_db.open_door().await
        };
        let (held, silenced) = tokio::join!(held, silenced);
        silenced?;
        assert!(matches!(held, Err(DbError::Unavailable(_))), "{held:?}");
        in_time(db.ping()).await?;
        db.close().await;
        test_db.close().await
    }
}
