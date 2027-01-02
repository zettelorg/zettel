//! Deletes rows that are of no use to anybody any more. They let nobody in as they are: every query that
//! asks for one looks at its time as well. But without this they would pile up for ever.

use std::time::Duration;

use sqlx::PgExecutor;

use crate::{Db, DbError};

/// How many rows one statement deletes, so that none holds many locks or takes long.
pub(crate) const BATCH: i64 = 1000;

/// How many statements there are at most for one kind of row. What is left then has to wait for the next
/// time.
pub(crate) const BATCHES: usize = 100;

/// When to look again for what was deleted, if nobody could say what that is.
const AGAIN: Duration = Duration::from_secs(60);

/// How long one of them may take. It holds a connection meanwhile.
pub(crate) const LIMIT: Duration = Duration::from_secs(10);

/// One kind of row, and when it is of no use.
///
/// The statement takes the most rows it may delete as `$1`. It leaves out those that somebody else has
/// locked, so it waits for nobody and no two wait for each other. A row that was changed since it was
/// found is looked at again.
#[derive(Debug)]
pub(crate) struct Expired {
    what: &'static str,
    sql: &'static str,
}

/// The rows of `$table` with the key `$key`, once `$when` is true.
macro_rules! expired {
    ($what:literal, $table:literal, $key:literal, $when:expr) => {
        Expired {
            what: $what,
            sql: concat!(
                "WITH old AS MATERIALIZED (SELECT ",
                $key,
                " FROM ",
                $table,
                " WHERE ",
                $when,
                " LIMIT $1 FOR UPDATE SKIP LOCKED) DELETE FROM ",
                $table,
                " WHERE (",
                $key,
                ") IN (SELECT ",
                $key,
                " FROM old)"
            ),
        }
    };
}

/// Sign-ins that did not come back from the provider.
pub(crate) const SSO_ATTEMPTS: Expired = expired!(
    "sign-ins at a provider that nobody finished",
    "sso_attempts",
    "state_sha256",
    "expires_at <= now()"
);

/// Questions whether to connect an account, without an answer.
pub(crate) const SSO_QUESTIONS: Expired = expired!(
    "questions about a connection that nobody answered",
    "sso_pending_links",
    "secret_sha256",
    "expires_at <= now()"
);

/// Sign-ins for the desktop app that nobody answered, or whose code the app never brought.
pub(crate) const SSO_FOR_THE_APP: Expired = expired!(
    "sign-ins to the desktop app that nobody finished",
    "sso_app_sign_ins",
    "id",
    "expires_at <= now()"
);

/// Everything that one statement deletes. With it go public links that have ended, each with a line in the log
/// (`public/ends.rs`), uploads that broke off (`files/incoming.rs`), imports that nobody started
/// (`imports/over.rs`), old notifications (`inbox/thin.rs`), and the bytes of files that are gone
/// (`files/dropped.rs`), and nothing else. Threads of comments that were never finished go with the rooms, which
/// know those that are being made (`comments/place.rs`).
///
/// Lines of the two audit logs are left out on purpose, however old they are and whatever they are about:
/// how long to keep a log is for the owner of the server to say. That of a workspace goes with the workspace: see
/// `OF_WORKSPACE` in `removal.rs`.
const ALL: [Expired; 17] = [
    // When a session is over is also said in `principal.rs`.
    expired!(
        "sessions",
        "sessions",
        "id",
        "expires_at <= now() OR last_seen_at <= now() - interval '30 days'"
    ),
    expired!(
        "reset links",
        "password_resets",
        "token_sha256",
        "expires_at <= now()"
    ),
    // The list of invites shows them for as long, and they can be renewed there.
    expired!(
        "invites that nobody accepted",
        "invites",
        "workspace_id, id",
        "accepted_at IS NULL AND expires_at <= now() - interval '30 days'"
    ),
    SSO_ATTEMPTS,
    SSO_QUESTIONS,
    SSO_FOR_THE_APP,
    // Whatever sends a request again by itself does it within a minute.
    expired!(
        "keys of changes",
        "done_changes",
        "user_id, key_sha256",
        "at <= now() - interval '1 day'"
    ),
    // Not a log of the server or of a workspace: one person looks at it to see what a program is up to.
    expired!(
        "lines about what programs changed",
        "token_activity",
        "workspace_id, id",
        "at <= now() - interval '90 days'"
    ),
    expired!(
        "counts of what programs read",
        "token_reads",
        "workspace_id, token_id, day",
        "day <= (now() AT TIME ZONE 'UTC')::date - 90"
    ),
    // Numbers only. Whoever pays a provider by the month can compare a year of them.
    expired!(
        "counts of what the assistant used",
        "ai_usage",
        "workspace_id, user_id, connection_id, day",
        "day <= (now() AT TIME ZONE 'UTC')::date - 400"
    ),
    // Those that were asked for and whose link never came into the text. What stores the text removes the others.
    expired!(
        "previews of links that are on no page",
        "link_previews",
        "workspace_id, id",
        concat!(
            "NOT ",
            crate::previews::life::shown_preview!("link_previews")
        )
    ),
    // The values first: a property that a hundred thousand pages have a value of goes in steps. Whoever restores it looks at
    // the same thirty days (`properties/manage.rs`).
    expired!(
        "values of properties that were deleted",
        "property_values",
        "workspace_id, page_id, property_id, slot",
        "(workspace_id, property_id) IN (SELECT workspace_id, id FROM properties
           WHERE deleted_at <= now() - interval '30 days')"
    ),
    expired!(
        "properties that were deleted",
        "properties",
        "workspace_id, id",
        "deleted_at <= now() - interval '30 days' AND NOT EXISTS (
           SELECT 1 FROM property_values v WHERE v.workspace_id = properties.workspace_id AND v.property_id = properties.id)"
    ),
    // The same for options, and the same thirty days (`properties/options.rs`).
    expired!(
        "pages that had an option which was deleted",
        "deleted_option_pages",
        "workspace_id, option_id, page_id",
        "(workspace_id, option_id) IN (SELECT workspace_id, id FROM deleted_options
           WHERE deleted_at <= now() - interval '30 days')"
    ),
    expired!(
        "options that were deleted",
        "deleted_options",
        "workspace_id, id",
        "deleted_at <= now() - interval '30 days' AND NOT EXISTS (
           SELECT 1 FROM deleted_option_pages p
            WHERE p.workspace_id = deleted_options.workspace_id AND p.option_id = deleted_options.id)"
    ),
    // Whoever undoes something does it soon.
    expired!(
        "what people took out of values",
        "taken_values",
        "workspace_id, page_id, property_id, user_id, token_id, slot",
        "taken_at <= now() - interval '30 days'"
    ),
    expired!(
        "counts of what was fetched for previews",
        "link_preview_use",
        "workspace_id, user_id, day",
        "day <= (now() AT TIME ZONE 'UTC')::date - 90"
    ),
];

impl Expired {
    /// Deletes up to `most` of them, and returns how many it were.
    pub(crate) async fn delete(
        &self,
        conn: impl PgExecutor<'_>,
        most: i64,
    ) -> Result<u64, DbError> {
        let deleted = sqlx::query(self.sql).bind(most).execute(conn).await?;
        Ok(deleted.rows_affected())
    }

    async fn delete_all(&self, db: &Db) -> anyhow::Result<u64> {
        let mut deleted = 0;
        for _ in 0..BATCHES {
            let batch = tokio::time::timeout(LIMIT, self.delete(&db.pool, BATCH)).await??;
            deleted += batch;
            if batch < BATCH.unsigned_abs() {
                break;
            }
        }
        Ok(deleted)
    }
}

impl Db {
    /// Deletes what has expired and is of no use to anybody. If that fails for one kind of row, the
    /// others go all the same. It can be stopped at any time, and done again. Returns as
    /// [`Db::clean_up_dropped`] does.
    pub async fn clean_up(&self) -> Option<Duration> {
        for expired in &ALL {
            report(expired.what, expired.delete_all(self).await);
        }
        let links = self.end_all_dead_links().await;
        report("public links that have ended", links.map_err(Into::into));
        let dropped = self.drop_dead_uploads().await;
        report("uploads that broke off", dropped.map_err(Into::into));
        let reports = self.drop_old_reports().await;
        report("imports that nobody started", reports.map_err(Into::into));
        report("old notifications", self.thin_inboxes().await);
        let left = self.end_left_workspaces().await;
        report(
            "workspaces of accounts that were deleted",
            left.map_err(Into::into),
        );
        self.clean_up_dropped().await
    }

    /// Waits until there is something for [`Db::clean_up_dropped`], since this was called the last time.
    pub async fn dropped(&self) {
        self.dropped.notified().await;
    }

    /// The part that need not wait for the next hour: what deleted accounts, workspaces, pages and uploads left behind.
    /// Returns in how long to do it again, if some of it could not be removed now.
    pub async fn clean_up_dropped(&self) -> Option<Duration> {
        let left = self.leave_with_deleted_accounts().await;
        let all_left = report(
            "after accounts that were deleted",
            left.map(|()| 0).map_err(Into::into),
        );
        let removed = self.remove_deleted().await;
        let again = removed
            .as_ref()
            .map_or(Some(AGAIN), |removed| removed.again);
        let count = removed.map(|removed| removed.count);
        report(
            "workspaces and trees of pages that were deleted",
            count.map_err(Into::into),
        );
        // After that, because their files are among these.
        let chunks = self.delete_dropped_chunks().await;
        let are_gone = report("files that are gone", chunks.map_err(Into::into));
        let chunks_again = (!are_gone).then_some(AGAIN);
        let leave_again = (!all_left).then_some(AGAIN);
        [again, chunks_again, leave_again]
            .into_iter()
            .flatten()
            .min()
    }
}

/// Returns whether that worked.
fn report(what: &str, deleted: anyhow::Result<u64>) -> bool {
    match deleted {
        Ok(0) => {}
        Ok(deleted) => tracing::info!(deleted, "cleaned up {what}"),
        Err(error) => {
            tracing::warn!(?error, "cannot clean up {what}");
            return false;
        }
    }
    true
}
