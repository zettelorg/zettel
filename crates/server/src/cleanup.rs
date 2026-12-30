//! Tidying up once an hour, and when the server starts. What was deleted, and the bytes of files that nobody has,
//! go at once.

use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval, sleep};
use tokio_util::sync::CancellationToken;
use zettel_db::Db;

const EVERY: Duration = Duration::from_secs(60 * 60);

/// Goes on until `stop` is cancelled. A clean-up that is under way then is given up, which leaves nothing
/// half done. Postgres ends the statement that it was at, maybe after the next server has begun: every part of
/// a clean-up stands another one beside it.
pub(crate) async fn run(db: Db, stop: CancellationToken) {
    let work = async {
        let mut times = interval(EVERY);
        times.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut again = None;
        loop {
            let later = again.unwrap_or(EVERY);
            again = tokio::select! {
                _ = times.tick() => db.clean_up().await,
                () = db.dropped() => db.clean_up_dropped().await,
                () = sleep(later), if again.is_some() => db.clean_up_dropped().await,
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
    use zettel_test_support::fixtures::{PageWorld, Tree, World};

    use super::*;

    /// What was deleted goes, also if it could not be removed at first, and nobody deletes anything else.
    #[tokio::test]
    async fn what_was_deleted_is_tried_again() -> Result<()> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        PageWorld::create(&test_db, &world.a).await?;
        let tree = Tree::new(&test_db, &world.a);
        tree.stop_removing().await?;
        let mark = "UPDATE workspaces SET deleted_at = now() WHERE slug = 'a'";
        assert_eq!(test_db.run(mark, &[]).await?, 1);
        let stop = CancellationToken::new();
        let mut jobs = JoinSet::new();
        let pause = Duration::from_secs(1);
        let db = Db::from_pool(test_db.pool().clone()).with_first_pause(pause);
        jobs.spawn(run(db, stop.clone()));
        let left = async || {
            let left = "SELECT id::text FROM workspaces WHERE deleted_at IS NOT NULL";
            test_db.texts(left, &[]).await
        };
        zettel_test_support::until("the removal was tried", async || {
            Ok(tree.stopped().await? >= 1)
        })
        .await?;
        assert_eq!(left().await?.len(), 1);
        tree.go_on_removing().await?;
        zettel_test_support::until("the workspace is gone", async || {
            Ok(left().await?.is_empty())
        })
        .await?;
        stop.cancel();
        while jobs.join_next().await.is_some() {}
        test_db.close().await
    }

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
        zettel_test_support::until("the link is gone", async || {
            Ok(test_db.texts(links, &[]).await?.is_empty())
        })
        .await?;
        assert!(jobs.try_join_next().is_none(), "it ended");
        stop.cancel();
        tokio::time::timeout(Duration::from_secs(5), jobs.join_next()).await?;
        test_db.close().await
    }
}
