//! Telling people that the text of a page mentions them, once the mention has stood for a while.
//!
//! What waits is in the database, with its time, so whoever does this can be stopped at any moment: until the one
//! transaction that writes the notification and says so of the mention, nobody is told, and after it nobody is told
//! again.

use std::collections::{BTreeMap, BTreeSet};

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
    /// this moment, under the lock of the workspace. **Somebody who cannot is not told, now or later**: the page
    /// may be closed to them on purpose, and nobody would expect to be told, weeks later, of a word in an old text.
    ///
    /// Whether it was done before, or by another server, does no harm: what is due is read under the lock.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. Then nothing was done, or all of it.
    pub async fn tell_of_mentions(&self, due: MentionsDue) -> Result<(), DbError> {
        retry(|| self.tell_of_mentions_once(due)).await
    }

    async fn tell_of_mentions_once(&self, due: MentionsDue) -> Result<(), DbError> {
        let workspace = WorkspaceId(due.workspace_id);
        let mut tx = match self.write_as_invitee(workspace, Unnamed::Machine).await {
            Err(DbError::Refused(Refusal::NO_WORKSPACE)) => return Ok(()),
            tx => tx?,
        };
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
        let (told, quiet): (Vec<DueRow>, Vec<DueRow>) = rows
            .into_iter()
            .partition(|row| readers.contains(&UserId(row.user_id)));
        let made = tell_readers(&mut tx, due, &told).await?;
        settle(&mut tx, due, (&told, &quiet)).await?;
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

/// Says of these mentions that they are dealt with, whoever was told.
async fn settle(
    tx: &mut LockedTx,
    due: MentionsDue,
    (told, quiet): (&[DueRow], &[DueRow]),
) -> Result<(), DbError> {
    let ids = |rows: &[DueRow]| -> Vec<String> {
        rows.iter().map(|row| row.mention_id.clone()).collect()
    };
    sqlx::query(
        "UPDATE page_mentions
            SET due_at = NULL, state = CASE WHEN mention_id = ANY($3) THEN 'told' ELSE 'quiet' END,
                author_id = CASE WHEN mention_id = ANY($3) THEN author_id END,
                via = CASE WHEN mention_id = ANY($3) THEN via END,
                token_name = CASE WHEN mention_id = ANY($3) THEN token_name END
          WHERE workspace_id = $1 AND page_id = $2 AND (mention_id = ANY($3) OR mention_id = ANY($4))",
    )
    .bind(due.workspace_id)
    .bind(due.page_id)
    .bind(ids(told))
    .bind(ids(quiet))
    .execute(tx.conn())
    .await?;
    Ok(())
}
