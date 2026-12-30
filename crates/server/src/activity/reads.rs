//! How much programs read. Counted in memory and stored every few seconds: a person has to be able to see
//! that a program read 900 pages last night, and no single one of them is worth waiting for the database.

use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval};
use zettel_api::{ApiTokenId, UserId, WorkspaceId};
use zettel_db::{Db, DbError, NewReads, Scope};
use zettel_ops::Operation;

use crate::AppState;

/// How often they are stored. What was counted since then is lost if the server crashes.
const EVERY: Duration = Duration::from_secs(10);

/// How long storing them may take.
const LIMIT: Duration = Duration::from_secs(5);

/// The operations that answer with the text of a page, a file, or what people say about a page.
const PAGES: [&str; 12] = [
    "read_page",
    "get_page_blocks",
    "get_page_recovery",
    "read_version",
    "get_version",
    "get_version_changes",
    "download_file",
    "list_threads",
    "get_thread",
    // One look at an inbox counts as one read, though it shows comments of up to 50 pages.
    "list_notifications",
    // What stands behind the links of a page.
    "list_previews",
    // What a page has of its properties.
    "list_page_properties",
];

/// And with parts of many.
const SEARCHES: [&str; 3] = ["search_pages", "search_rows", "download_rows"];

/// Those that answer with the text of many pages. Whoever writes such an answer counts each page when it is in
/// it: see [`ReadCounts::add_exported`].
#[cfg(test)]
const EXPORTS: [&str; 3] = [
    "download_workspace_export",
    "download_space_export",
    "download_page_export",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct Count {
    pages: u32,
    searches: u32,
}

impl Count {
    fn of(operation: &str) -> Option<Self> {
        if PAGES.contains(&operation) {
            Some(Self {
                pages: 1,
                searches: 0,
            })
        } else if SEARCHES.contains(&operation) {
            Some(Self {
                pages: 0,
                searches: 1,
            })
        } else {
            None
        }
    }

    fn add(&mut self, more: Self) {
        self.pages = self.pages.saturating_add(more.pages);
        self.searches = self.searches.saturating_add(more.searches);
    }
}

type Key = (WorkspaceId, UserId, ApiTokenId);

/// What has been read and is not stored yet. It has one entry at most for each valid token.
#[derive(Debug, Default)]
pub(crate) struct ReadCounts {
    unstored: Mutex<HashMap<Key, Count>>,
}

impl ReadCounts {
    /// Counts an answer that a program got, if it is one of those that count.
    pub(super) fn add(&self, scope: &Scope, operation: &Operation) {
        let (Some(token), Some(count)) = (scope.token(), Count::of(operation.id.as_str())) else {
            return;
        };
        self.count((scope.workspace_id(), scope.user_id(), token), count);
    }

    /// Counts a page that is in the export of a program now.
    pub(crate) fn add_exported(&self, scope: &Scope) {
        let Some(token) = scope.token() else {
            return;
        };
        let page = Count {
            pages: 1,
            searches: 0,
        };
        self.count((scope.workspace_id(), scope.user_id(), token), page);
    }

    fn count(&self, key: Key, count: Count) {
        self.counts().entry(key).or_default().add(count);
    }

    /// Nothing that holds the lock can leave a count half changed, so a panic does not spoil it.
    fn counts(&self) -> MutexGuard<'_, HashMap<Key, Count>> {
        self.unstored.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Stores what is new. If that fails, it is new the next time as well.
    async fn store(&self, db: &Db) {
        let taken = std::mem::take(&mut *self.counts());
        if taken.is_empty() {
            return;
        }
        let new: Vec<_> = taken.iter().map(|(key, count)| row(*key, *count)).collect();
        let stored = tokio::time::timeout(LIMIT, db.add_token_reads(&new)).await;
        let stored = stored.unwrap_or_else(|elapsed| Err(DbError::Unavailable(elapsed.into())));
        if let Err(error) = stored {
            let error = anyhow::Error::from(error);
            tracing::warn!(?error, "how much programs read is not stored yet");
            for (key, count) in taken {
                self.count(key, count);
            }
        }
    }
}

fn row((workspace_id, user_id, token_id): Key, count: Count) -> NewReads {
    NewReads {
        workspace_id,
        user_id,
        token_id,
        pages: count.pages,
        searches: count.searches,
    }
}

impl AppState {
    /// Stores how much programs have read since the last time. Also call it once nobody is served any more.
    pub async fn store_token_reads(&self) {
        self.read_counts().store(self.db()).await;
    }
}

/// Stores how much programs read, again and again until the server begins to stop.
pub async fn keep_token_reads(state: AppState) {
    let mut times = interval(EVERY);
    times.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Only waiting can be interrupted. What is being stored has been taken out, and would be lost.
    while (state.shutdown().run_until_cancelled(times.tick()).await).is_some() {
        state.store_token_reads().await;
    }
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use tokio::task::JoinSet;
    use zettel_test_support::TestDb;
    use zettel_test_support::fixtures::World;

    use super::*;
    use crate::Config;
    use crate::openapi::catalog;

    const COUNTS: &str = "SELECT pages || ' ' || searches FROM token_reads ORDER BY day";

    #[test]
    fn only_what_gives_out_text_counts() {
        let count = |pages, searches| Some(Count { pages, searches });
        assert_eq!(Count::of("read_page"), count(1, 0));
        assert_eq!(Count::of("download_file"), count(1, 0));
        assert_eq!(Count::of("search_pages"), count(0, 1));
        // The names in the lists are those of routes.
        let operations = catalog().unwrap().operations().iter();
        let ids: Vec<_> = operations.map(|operation| operation.id.as_str()).collect();
        let counted = |id: &&str| Count::of(id).is_some();
        let mut counted: Vec<_> = ids.iter().copied().filter(counted).collect();
        counted.sort_unstable();
        let mut expected = [PAGES.as_slice(), &SEARCHES].concat();
        expected.sort_unstable();
        assert_eq!(counted, expected);
        // An export counts its pages by itself, one by one, and its answer is no page more.
        for export in EXPORTS {
            assert!(ids.contains(&export), "{export} is no route");
            assert_eq!(Count::of(export), None);
        }
        let exports = ids.iter().filter(|id| id.ends_with("_export"));
        assert_eq!(
            exports.count(),
            EXPORTS.len(),
            "an export that counts nothing"
        );
    }

    async fn state() -> Result<(TestDb, Key, AppState)> {
        let test_db = TestDb::new().await?;
        let world = World::create(&test_db).await?;
        let key = (world.a.id, world.a.member.id, world.a.token);
        let db = Db::from_pool(test_db.pool().clone());
        Ok((test_db, key, AppState::new(db, Config::for_tests())))
    }

    #[tokio::test]
    async fn a_hundred_reads_at_once_are_a_hundred() -> Result<()> {
        let (test_db, key, state) = state().await?;
        let mut reading = JoinSet::new();
        for _ in 0..100 {
            let state = state.clone();
            reading.spawn(async move {
                state
                    .read_counts()
                    .count(key, Count::of("read_page").unwrap());
                state.store_token_reads().await;
            });
        }
        while let Some(done) = reading.join_next().await {
            done?;
        }
        state
            .read_counts()
            .count(key, Count::of("search_pages").unwrap());
        assert_eq!(
            test_db.texts(COUNTS, &[]).await?,
            [Some("100 0".to_owned())]
        );
        state.store_token_reads().await;
        state.store_token_reads().await;
        assert_eq!(
            test_db.texts(COUNTS, &[]).await?,
            [Some("100 1".to_owned())]
        );
        test_db.close().await
    }

    #[tokio::test]
    async fn what_cannot_be_stored_is_stored_the_next_time() -> Result<()> {
        let (test_db, key, state) = state().await?;
        state
            .read_counts()
            .count(key, Count::of("read_page").unwrap());
        test_db
            .run("ALTER TABLE token_reads RENAME TO away", &[])
            .await?;
        state.store_token_reads().await;
        test_db
            .run("ALTER TABLE away RENAME TO token_reads", &[])
            .await?;
        state
            .read_counts()
            .count(key, Count::of("read_page").unwrap());
        state.store_token_reads().await;
        assert_eq!(test_db.texts(COUNTS, &[]).await?, [Some("2 0".to_owned())]);
        test_db.close().await
    }

    #[tokio::test]
    async fn they_are_stored_by_themselves_until_the_server_stops() -> Result<()> {
        let (test_db, key, state) = state().await?;
        state
            .read_counts()
            .count(key, Count::of("read_page").unwrap());
        let mut jobs = JoinSet::new();
        jobs.spawn(keep_token_reads(state.clone()));
        zettel_test_support::until_found(&test_db, COUNTS).await?;
        assert!(jobs.try_join_next().is_none(), "it ended");
        state.shutdown().cancel();
        tokio::time::timeout(Duration::from_secs(5), jobs.join_next()).await?;
        test_db.close().await
    }
}
