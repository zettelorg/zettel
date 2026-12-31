//! Telling people that the text of a page mentions them, once the mention has stood for a while.
//!
//! What waits is in the database, with its time, so whoever does this can be stopped at any moment: until the one
//! transaction that writes the notification and says so of the mention, nobody is told, and after it nobody is told
//! again.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{NotificationKind, PageId, UserId, WorkspaceId};

use super::notify::{News, tell};
use super::recipients::readers_of;
use crate::once::Unnamed;
use crate::write::{LockedTx, retry};
use crate::{Db, DbError, Refusal, WorkspaceSignal};

/// How many pages are looked for at a time.
const PAGES: i64 = 100;

/// How many people are told in one transaction: everybody who writes in the workspace waits for it.
const AT_ONCE: i64 = 500;

/// A page with mentions whose people are to be told now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, FromRow)]
pub struct MentionsDue {
    workspace_id: Uuid,
    page_id: Uuid,
}

impl MentionsDue {
    #[must_use]
    pub fn page_id(self) -> PageId {
        PageId(self.page_id)
    }
}

/// How long after a look somebody is looked for again who could not open the page.
const LOOK_AGAIN: Duration = Duration::from_hours(1);

/// How long this waits for a page whose text is being read. **It has the lock of the workspace meanwhile**, and with it
/// everybody waits who writes there: a long text keeps its page for a while, and the next look finds the mention still.
const PAGE_LIMIT: &str = "200ms";

/// A mention that has waited for long enough.
#[derive(Debug, FromRow)]
struct DueRow {
    mention_id: String,
    user_id: Uuid,
    author_id: Uuid,
}

impl Db {
    /// The pages with somebody to tell, those that have waited longest first, and some at a time. A page in the trash is
    /// none of them: its mentions wait until it is back.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn mentions_due(&self) -> Result<Vec<MentionsDue>, DbError> {
        let due = sqlx::query_as(
            "SELECT m.workspace_id, m.page_id FROM page_mentions m
               JOIN pages p ON p.workspace_id = m.workspace_id AND p.id = m.page_id AND p.trashed_at IS NULL
               JOIN access_lists l ON l.workspace_id = p.workspace_id AND l.id = p.access_list_id AND l.deleted_at IS NULL
               JOIN workspaces w ON w.id = m.workspace_id AND w.deleted_at IS NULL
              WHERE m.due_at <= now()
              GROUP BY m.workspace_id, m.page_id ORDER BY min(m.due_at), m.page_id LIMIT $1",
        );
        Ok(due.bind(PAGES).fetch_all(&self.pool).await?)
    }

    /// Tells the people whose mentions on this page have waited for long enough: those who can open the page at
    /// this moment, under the lock of the workspace. Somebody who cannot is looked for again every hour, until
    /// [`MAY_BE_LET_IN`](super::MAY_BE_LET_IN) after the mention was written: whoever shares a page after they have
    /// written it means the people in it. After that nobody is told, because nobody would expect to hear, weeks later,
    /// of a word in an old text.
    ///
    /// Whether it was done before, or by another server, does no harm: what is due is read under the lock.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, also because the page is busy. Then nothing was done, or all of it.
    pub async fn tell_of_mentions(&self, due: MentionsDue) -> Result<(), DbError> {
        retry(|| self.tell_of_mentions_once(due)).await
    }

    async fn tell_of_mentions_once(&self, due: MentionsDue) -> Result<(), DbError> {
        let workspace = WorkspaceId(due.workspace_id);
        let mut tx = match self.write_as_invitee(workspace, Unnamed::Machine).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(()),
            tx => tx?,
        };
        sqlx::query("SELECT set_config('lock_timeout', $1, TRUE)")
            .bind(PAGE_LIMIT)
            .execute(tx.conn())
            .await?;
        // The page after the workspace, as everybody locks them. So its text is not read anew meanwhile.
        let list: Option<Uuid> = sqlx::query_scalar(
            "SELECT p.access_list_id FROM pages p
               JOIN access_lists l ON l.workspace_id = p.workspace_id AND l.id = p.access_list_id AND l.deleted_at IS NULL
              WHERE p.workspace_id = $1 AND p.id = $2 AND p.trashed_at IS NULL FOR NO KEY UPDATE OF p",
        )
        .bind(due.workspace_id)
        .bind(due.page_id)
        .fetch_optional(tx.conn())
        .await?;
        let Some(list) = list else {
            return Ok(());
        };
        let rows: Vec<DueRow> = sqlx::query_as(
            "SELECT mention_id, user_id, author_id FROM page_mentions
              WHERE workspace_id = $1 AND page_id = $2 AND due_at <= now()
              ORDER BY due_at, mention_id LIMIT $3",
        )
        .bind(due.workspace_id)
        .bind(due.page_id)
        .bind(AT_ONCE)
        .fetch_all(tx.conn())
        .await?;
        if rows.is_empty() {
            return Ok(());
        }
        let people: BTreeSet<Uuid> = rows.iter().map(|row| row.user_id).collect();
        let readers = readers_of(tx.conn(), (due.workspace_id, list), people).await?;
        let (told, shut_out): (Vec<DueRow>, Vec<DueRow>) = rows
            .into_iter()
            .partition(|row| readers.contains(&UserId(row.user_id)));
        let made = tell_readers(&mut tx, due, &told).await?;
        are_told(&mut tx, due, &told).await?;
        wait_on(&mut tx, due, &shut_out).await?;
        if !made.is_empty() {
            tx.signal(WorkspaceSignal::InboxChanged(made.into_iter().collect()));
        }
        tx.commit().await
    }
}

/// Writes the notifications, those of each writer together, and returns who has one more.
async fn tell_readers(
    tx: &mut LockedTx,
    due: MentionsDue,
    told: &[DueRow],
) -> Result<BTreeSet<UserId>, DbError> {
    let mut by_writer: BTreeMap<Uuid, Vec<&DueRow>> = BTreeMap::new();
    for row in told {
        by_writer.entry(row.author_id).or_default().push(row);
    }
    let mut made = BTreeSet::new();
    for (writer, rows) in by_writer {
        let kind = NotificationKind::PageMention.as_str();
        let news = News {
            page: PageId(due.page_id),
            comment: None,
            writer: UserId(writer),
            people: rows.iter().map(|row| row.user_id).collect(),
            kinds: vec![kind; rows.len()],
            mentions: rows
                .iter()
                .map(|row| Some(row.mention_id.as_str()))
                .collect(),
        };
        made.extend(tell(tx.conn(), due.workspace_id, news).await?);
    }
    Ok(made)
}

fn ids(rows: &[DueRow]) -> Vec<&str> {
    rows.iter().map(|row| row.mention_id.as_str()).collect()
}

/// Says of these mentions that their people were told.
async fn are_told(tx: &mut LockedTx, due: MentionsDue, told: &[DueRow]) -> Result<(), DbError> {
    if told.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE page_mentions SET state = 'told', due_at = NULL, waits_until = NULL
          WHERE workspace_id = $1 AND page_id = $2 AND mention_id = ANY($3)",
    )
    .bind(due.workspace_id)
    .bind(due.page_id)
    .bind(ids(told))
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Has the mentions of those who cannot open the page wait on, or be quiet if they have waited for long enough.
async fn wait_on(tx: &mut LockedTx, due: MentionsDue, shut_out: &[DueRow]) -> Result<(), DbError> {
    if shut_out.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "UPDATE page_mentions m
            SET due_at = CASE WHEN waits THEN LEAST(now() + make_interval(secs => $4), m.waits_until) END,
                state = CASE WHEN waits THEN m.state ELSE 'quiet' END,
                waits_until = CASE WHEN waits THEN m.waits_until END,
                author_id = CASE WHEN waits THEN m.author_id END,
                via = CASE WHEN waits THEN m.via END,
                token_name = CASE WHEN waits THEN m.token_name END
           FROM (SELECT mention_id, waits_until > now() AS waits FROM page_mentions
                  WHERE workspace_id = $1 AND page_id = $2 AND mention_id = ANY($3)) still
          WHERE m.workspace_id = $1 AND m.page_id = $2 AND m.mention_id = still.mention_id",
    )
    .bind(due.workspace_id)
    .bind(due.page_id)
    .bind(ids(shut_out))
    .bind(LOOK_AGAIN.as_secs_f64())
    .execute(tx.conn())
    .await?;
    Ok(())
}
