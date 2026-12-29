//! Whether what is stored of comments can be read, and whether what people were told of them is about a comment
//! that is there, for whoever looks through all of them.

use sqlx::postgres::PgRow;
use sqlx::{FromRow, Postgres};
use uuid::Uuid;
use zettel_api::{
    CommentId, CommentQuote, PageId, ThreadAnchor, ThreadId, ThreadState, WorkspaceId,
};

use super::read::PLACING;
use super::rows::read_body;
use crate::inspect::{Walk, Way, count_blocks, in_block};
use crate::{Db, DbError};

/// What is wrong with a thread or a comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentDamage {
    /// A thread has no comment.
    Empty,
    /// What a thread is about, or its state, is a word that this version does not know.
    Word,
    /// What a comment says is no body of a comment.
    Body,
    /// The words that a thread is about, as they were stored, are no quote.
    Quote,
    /// Somebody was told of a comment in a thread of a page, and it is not there: it is in another thread, or
    /// on another page. Nobody is shown such a notification.
    Told,
}

/// A thread, or one comment of it, that is damaged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DamagedComment {
    pub page: PageId,
    pub thread: ThreadId,
    /// `None` if it is about the thread.
    pub comment: Option<CommentId>,
    pub damage: CommentDamage,
}

/// What was looked at in one part of the way.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InspectedComments {
    /// How many threads or comments there were.
    pub looked_at: u64,
    pub damaged: Vec<DamagedComment>,
}

/// A row with the key that the way goes by.
trait Keyed {
    fn key(&self) -> (Uuid, Uuid);
}

#[derive(FromRow)]
struct ThreadRow {
    workspace_id: Uuid,
    id: Uuid,
    page_id: Uuid,
    anchor: String,
    quote: Option<String>,
    state: String,
    has_comment: bool,
}

#[derive(FromRow)]
struct CommentRow {
    workspace_id: Uuid,
    id: Uuid,
    page_id: Uuid,
    thread_id: Uuid,
    body: String,
}

/// A notification about a comment.
#[derive(FromRow)]
struct ToldRow {
    workspace_id: Uuid,
    id: Uuid,
    page_id: Uuid,
    thread_id: Uuid,
    comment_id: Uuid,
    /// Whether the comment is in that thread of that page.
    is_there: bool,
}

impl Keyed for ToldRow {
    fn key(&self) -> (Uuid, Uuid) {
        (self.workspace_id, self.id)
    }
}

impl Keyed for ThreadRow {
    fn key(&self) -> (Uuid, Uuid) {
        (self.workspace_id, self.id)
    }
}

impl Keyed for CommentRow {
    fn key(&self) -> (Uuid, Uuid) {
        (self.workspace_id, self.id)
    }
}

impl ThreadRow {
    fn damage(&self) -> Option<CommentDamage> {
        // A thread whose words were never marked is not there, and is taken away in time: no damage.
        let is_about =
            ThreadAnchor::KINDS.contains(&self.anchor.as_str()) || self.anchor == PLACING;
        let is_known = is_about && ThreadState::try_from(self.state.as_str()).is_ok();
        let quote = self.quote.clone().map(CommentQuote::try_from);
        if !is_known {
            Some(CommentDamage::Word)
        } else if !self.has_comment {
            Some(CommentDamage::Empty)
        } else if quote.is_some_and(|quote| quote.is_err()) {
            Some(CommentDamage::Quote)
        } else {
            None
        }
    }
}

macro_rules! threads {
    ($($which:tt)+) => {
        concat!(
            "SELECT t.workspace_id, t.id, t.page_id, t.anchor, t.quote, t.state,
                    EXISTS (SELECT 1 FROM comments c
                             WHERE c.workspace_id = t.workspace_id AND c.page_id = t.page_id
                               AND c.thread_id = t.id) AS has_comment
               FROM comment_threads t WHERE ",
            $($which)+
        )
    };
}

macro_rules! comments {
    ($($which:tt)+) => {
        concat!(
            "SELECT c.workspace_id, c.id, c.page_id, c.thread_id, c.body::text AS body
               FROM comments c WHERE ",
            $($which)+
        )
    };
}

macro_rules! told {
    ($($which:tt)+) => {
        concat!(
            "SELECT n.workspace_id, n.id, n.page_id, n.thread_id, n.comment_id,
                    EXISTS (SELECT 1 FROM comments c
                             WHERE c.workspace_id = n.workspace_id AND c.page_id = n.page_id
                               AND c.thread_id = n.thread_id AND c.id = n.comment_id) AS is_there
               FROM notifications n WHERE n.comment_id IS NOT NULL AND ",
            $($which)+
        )
    };
}

/// The rows after a key: `$1` and `$2` are the key, `$3` the last workspace and `$4` how many.
macro_rules! after_key {
    ($row:literal) => {
        concat!(
            "(",
            $row,
            ".workspace_id, ",
            $row,
            ".id) > ($1, $2) AND ",
            $row,
            ".workspace_id <= $3 ORDER BY ",
            $row,
            ".workspace_id, ",
            $row,
            ".id LIMIT $4"
        )
    };
}

/// The two statements for one table: by its keys, and by its blocks, with how many blocks it has.
struct Ways {
    by_key: &'static str,
    by_block: &'static str,
    blocks: &'static str,
}

const THREADS: Ways = Ways {
    by_key: threads!(after_key!("t")),
    by_block: threads!(in_block!("t.ctid"), " AND t.workspace_id BETWEEN $2 AND $3"),
    blocks: count_blocks!("comment_threads"),
};

const COMMENTS: Ways = Ways {
    by_key: comments!(after_key!("c")),
    by_block: comments!(in_block!("c.ctid"), " AND c.workspace_id BETWEEN $2 AND $3"),
    blocks: count_blocks!("comments"),
};

const TOLD: Ways = Ways {
    by_key: told!(after_key!("n")),
    by_block: told!(in_block!("n.ctid"), " AND n.workspace_id BETWEEN $2 AND $3"),
    blocks: count_blocks!("notifications"),
};

impl Db {
    /// The next rows of a table on this way, up to `limit` of them, or those of one block. `None` at its end.
    async fn next_rows<Row>(
        &self,
        walk: &mut Walk,
        limit: u32,
        ways: &Ways,
    ) -> Result<Option<Vec<Row>>, DbError>
    where
        Row: Keyed + Send + Unpin + for<'r> FromRow<'r, PgRow>,
    {
        if let Way::ByBlock { .. } = walk.way {
            let Some(block) = walk.next_block(self, ways.blocks).await? else {
                return Ok(None);
            };
            let rows = sqlx::query_as::<Postgres, Row>(ways.by_block)
                .bind(block)
                .bind(walk.after.0)
                .bind(walk.last_workspace);
            return Ok(Some(rows.fetch_all(&self.pool).await?));
        }
        let rows = sqlx::query_as::<Postgres, Row>(ways.by_key)
            .bind(walk.after.0)
            .bind(walk.after.1)
            .bind(walk.last_workspace)
            .bind(i64::from(limit));
        let rows = rows.fetch_all(&self.pool).await?;
        let Some(last) = rows.last() else {
            return Ok(None);
        };
        walk.after = last.key();
        Ok(Some(rows))
    }

    /// Whether a page with something wrong about its comments is there to stay. One that is being removed
    /// loses its comments before its threads, and that is no damage.
    async fn stays(&self, workspace: Uuid, page: Uuid) -> Result<bool, DbError> {
        self.page_is_kept(WorkspaceId(workspace), PageId(page))
            .await
    }

    /// Looks at the next threads on this way, up to `limit` of them, or those of one block: whether each has
    /// a comment, and is about something and in a state that this version knows. `None` at the end of the way.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_threads(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<InspectedComments>, DbError> {
        let Some(rows) = self.next_rows::<ThreadRow>(walk, limit, &THREADS).await? else {
            return Ok(None);
        };
        let mut found = InspectedComments {
            looked_at: rows.len() as u64,
            damaged: Vec::new(),
        };
        for row in rows {
            if let Some(damage) = row.damage()
                && self.stays(row.workspace_id, row.page_id).await?
            {
                found.damaged.push(DamagedComment {
                    page: PageId(row.page_id),
                    thread: ThreadId(row.id),
                    comment: None,
                    damage,
                });
            }
        }
        Ok(Some(found))
    }

    /// Reads what the next comments on this way say, up to `limit` of them, or those of one block. `None` at
    /// the end of the way.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_comments(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<InspectedComments>, DbError> {
        let Some(rows) = self.next_rows::<CommentRow>(walk, limit, &COMMENTS).await? else {
            return Ok(None);
        };
        let mut found = InspectedComments {
            looked_at: rows.len() as u64,
            damaged: Vec::new(),
        };
        for row in rows {
            if read_body(&row.body).is_none() && self.stays(row.workspace_id, row.page_id).await? {
                found.damaged.push(DamagedComment {
                    page: PageId(row.page_id),
                    thread: ThreadId(row.thread_id),
                    comment: Some(CommentId(row.id)),
                    damage: CommentDamage::Body,
                });
            }
        }
        Ok(Some(found))
    }

    /// Looks at the next notifications about comments on this way, up to `limit` of them, or those of one
    /// block: whether the comment of each is in the thread and on the page that the notification names. `None`
    /// at the end of the way.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_notifications(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<InspectedComments>, DbError> {
        let Some(rows) = self.next_rows::<ToldRow>(walk, limit, &TOLD).await? else {
            return Ok(None);
        };
        let mut found = InspectedComments {
            looked_at: rows.len() as u64,
            damaged: Vec::new(),
        };
        for row in rows {
            if !row.is_there && self.stays(row.workspace_id, row.page_id).await? {
                found.damaged.push(DamagedComment {
                    page: PageId(row.page_id),
                    thread: ThreadId(row.thread_id),
                    comment: Some(CommentId(row.comment_id)),
                    damage: CommentDamage::Told,
                });
            }
        }
        Ok(Some(found))
    }
}
