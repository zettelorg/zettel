//! Links whose time comes, and links that ended without the lock of their workspace: work for the background.
//!
//! **A mark that says "Public" goes as soon as no link shows the page**, on every screen that is open:
//!
//! - Nobody does anything at the moment at which the day of a link is over. So this knows the next such moment, and
//!   takes the link away then, which tells its readers. A list that somebody asks for leaves such a link out and takes
//!   nothing away.
//! - An account ends its links while it holds no lock of a workspace (`end_links_of`). Somebody may have read such a
//!   link at that moment, moved a page below it, and told everybody that the page is public: the end of the link knew
//!   nothing of that page. So each such workspace is looked at
//!   once more, **with** the lock: whoever has read the link has stored their change by then, and whoever comes later
//!   does not find it.
//!
//! What waits for the second look is in memory alone, at most what the links showed that have ended. If the server
//! stops before it, so do all screens that it could have told, and links that are not good are taken away at the start.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use sqlx::types::Uuid;
use tokio::sync::Notify;
use tokio::time::Instant;
use zettel_api::{PageId, PublicReach, WorkspaceId};

use crate::steps::{in_time, statement};
use crate::{Db, DbError};

/// What links showed that have ended, by the workspace to look at.
pub(crate) type Ended = BTreeMap<WorkspaceId, BTreeSet<(PageId, PublicReach)>>;

/// How long nobody looks at most. The clock of the database may be set.
const LOOK_AGAIN: Duration = Duration::from_secs(60 * 60);
/// A little later than the moment itself, so that it has passed.
const PASSED: Duration = Duration::from_millis(20);

/// What there is to do, and that there may be something new.
#[derive(Debug, Clone, Default)]
pub(crate) struct LinkEnds {
    due: Arc<Notify>,
    again: Arc<Mutex<Ended>>,
}

impl LinkEnds {
    /// Somebody may have given a link another end.
    pub(crate) fn look(&self) {
        self.due.notify_one();
    }

    /// Links have ended without the lock of their workspaces, and that is stored.
    pub(crate) fn look_again(&self, ended: Ended) {
        if ended.is_empty() {
            return;
        }
        let mut again = self.again.lock().unwrap_or_else(PoisonError::into_inner);
        for (workspace, shown) in ended {
            again.entry(workspace).or_default().extend(shown);
        }
        drop(again);
        self.look();
    }

    fn take(&self) -> Ended {
        std::mem::take(&mut *self.again.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl Db {
    /// Waits until there may be something for [`Db::end_links_that_are_due`], since this was called the last time.
    pub async fn links_due(&self) {
        self.link_ends.due.notified().await;
    }

    /// Takes away the public links whose time is over, looks once more at the workspaces in which an account has ended
    /// its links, and tells everybody who has one of the pages open. Returns how long there is nothing to do then,
    /// unless [`Db::links_due`] says otherwise.
    ///
    /// # Errors
    ///
    /// Fails if the database does. What was not done is still to be done.
    pub async fn end_links_that_are_due(&self) -> Result<Duration, DbError> {
        let mut again = self.link_ends.take();
        while let Some((workspace, shown)) = again.first_key_value() {
            let links: Vec<_> = shown.iter().copied().collect();
            if let Err(error) = in_time(self.take_dead_links(*workspace, &links)).await {
                self.link_ends.look_again(again);
                return Err(error);
            }
            again.pop_first();
        }
        let began = Instant::now();
        // Both by one clock and at one moment, so that no link is between the two.
        let due = sqlx::query_as::<_, (Vec<Uuid>, Option<f64>)>(
            "SELECT coalesce(array_agg(DISTINCT workspace_id) FILTER (WHERE ends_at <= now()), '{}'),
                    extract(epoch FROM min(ends_at) FILTER (WHERE ends_at > now()) - now())::float8
               FROM public_links WHERE ends_at IS NOT NULL",
        );
        let (over, next) = statement(due.fetch_one(&self.pool)).await?;
        for workspace in over {
            in_time(self.end_dead_links_now(WorkspaceId(workspace))).await?;
        }
        let next = next.and_then(|seconds| Duration::try_from_secs_f64(seconds).ok());
        let next = next.map_or(LOOK_AGAIN, |next| (next + PASSED).min(LOOK_AGAIN));
        Ok(next.saturating_sub(began.elapsed()))
    }
}
