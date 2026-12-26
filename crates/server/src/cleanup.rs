//! Tidying up once an hour, and when the server starts. What was deleted, and the bytes of files that nobody has,
//! go at once.

use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval, sleep};
use tokio_util::sync::CancellationToken;
use zettel_db::Db;

const EVERY: Duration = Duration::from_secs(60 * 60);

/// When what was deleted is still there, because the database was gone.
const AGAIN: Duration = Duration::from_secs(60);

/// Goes on until `stop` is cancelled. A clean-up that is under way then is given up, which leaves nothing
/// half done.
pub(crate) async fn run(db: Db, stop: CancellationToken) {
    let work = async {
        let mut times = interval(EVERY);
        times.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut is_done = true;
        loop {
            is_done = tokio::select! {
                _ = times.tick() => db.clean_up().await,
                () = db.dropped() => db.clean_up_dropped().await,
                () = sleep(AGAIN), if !is_done => db.clean_up_dropped().await,
            };
        }
    };
    // `None`: it was stopped, the only way out.
    let _: Option<()> = stop.run_until_cancelled(work).await;
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use tokio::task::JoinSet;
    use zettel_test_support::TestDb;
    use zettel_test_support::fixtures::World;

    use super::*;

    #[tokio::test]
    async fn it_begins_at_once_and_ends_when_the_server_does() -> Result<()> {
        let test_db = TestDb::new().await?;
        World::create(&test_db).await?;
        let expire = "UPDATE password_resets SET expires_at = now()";
        assert_eq!(test_db.run(expire, &[]).await?, 1);
        let stop = CancellationToken::new();
        let mut jobs = JoinSet::new();
        jobs.spawn(run(Db::from_pool(test_db.pool().clone()), stop.clone()));
        let links = "SELECT user_id::text FROM password_resets";
        while !test_db.texts(links, &[]).await?.is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(jobs.try_join_next().is_none(), "it ended");
        stop.cancel();
        tokio::time::timeout(Duration::from_secs(5), jobs.join_next()).await?;
        test_db.close().await
    }
}
