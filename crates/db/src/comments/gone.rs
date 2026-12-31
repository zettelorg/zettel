//! What goes: a comment, a thread with all that was said in it, and the mark that a thread leaves on the words
//! of its page.
//!
//! The rows of a thread go in one transaction, and its mark is in the text of the page, which only the page's
//! room writes. So the mark is taken off afterwards, and until then a row says that it is still to go
//! (`comment_marks_left`), written by the transaction that deletes the thread: whatever stops the server or
//! refuses the page in between delays the removal and never loses it. Meanwhile it is the mark of no thread,
//! which nobody is shown anything for and which takes no room from the marks of threads.

use sqlx::postgres::PgQueryResult;
use uuid::Uuid;
use zettel_api::{CommentId, PageId, ThreadId, UserId, WorkspaceId};

use super::read::{said_in, there, this_thread};
use super::write::vanished;
use crate::body::BodyRef;
use crate::inbox::{Gone, forget};
use crate::steps::statement;
use crate::tree::{LivePage, part};
use crate::write::WorkspaceTx;
use crate::{Db, DbError};

/// What a thread that was deleted leaves in the text of its page. Whoever has one asks the page's room to take
/// the mark off, and then says that it is gone ([`Db::mark_taken_off`]). One that is dropped is found again
/// ([`Db::marks_left`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "the mark that a deleted thread leaves is taken off the text of its page"]
pub enum LeftInText {
    /// It was about the page, or it is still there.
    Nothing,
    /// Its mark, unless its words are gone as well.
    Mark(MarkLeft),
}

/// The mark of a thread that is gone, which is written down as still to be taken off the text of its page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use = "the mark that a deleted thread leaves is taken off the text of its page"]
pub struct MarkLeft {
    body: BodyRef,
    thread: ThreadId,
    by: UserId,
}

impl MarkLeft {
    pub(super) const fn of(body: BodyRef, thread: ThreadId, by: UserId) -> Self {
        Self { body, thread, by }
    }

    /// The page whose text has it.
    #[must_use]
    pub const fn body(&self) -> BodyRef {
        self.body
    }

    /// The thread that is gone.
    #[must_use]
    pub const fn thread(&self) -> ThreadId {
        self.thread
    }

    /// Who deleted the thread: the text is written because of them.
    #[must_use]
    pub const fn deleted_by(&self) -> UserId {
        self.by
    }
}

/// Refuses to go on unless a statement changed the one row that was looked up before it.
pub(super) fn one_row(done: &PgQueryResult) -> Result<(), DbError> {
    if done.rows_affected() == 1 {
        Ok(())
    } else {
        Err(vanished())
    }
}

/// Takes one comment of a thread away, and what people were told of it.
pub(super) async fn remove_comment(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
) -> Result<(), DbError> {
    forget(tx, page, Gone::Comment(comment)).await?;
    let gone = sqlx::query(concat!(
        "DELETE FROM comments c WHERE ",
        said_in!("c", "$2", "$3"),
        " AND c.id = $4",
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .bind(comment.0)
    .execute(tx.conn())
    .await?;
    one_row(&gone)
}

/// Takes a thread of a page away, and its comments with it, and what people were told of them, and writes
/// down what it leaves in the text, which it gives back.
pub(super) async fn remove_thread(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
    left: LeftInText,
) -> Result<LeftInText, DbError> {
    forget(tx, page, Gone::Thread(thread)).await?;
    let gone = sqlx::query(concat!(
        "DELETE FROM comment_threads t WHERE ",
        this_thread!("t", "$2", "$3"),
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .execute(tx.conn())
    .await?;
    one_row(&gone)?;
    match left {
        LeftInText::Nothing => {}
        LeftInText::Mark(_) => {
            sqlx::query(
                "INSERT INTO comment_marks_left (workspace_id, page_id, thread_id, deleted_by)
                 VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
            )
            .bind(tx.scope().workspace_id().0)
            .bind(page.page_id().0)
            .bind(thread.0)
            .bind(tx.scope().user_id().0)
            .execute(tx.conn())
            .await?;
        }
    }
    Ok(left)
}

impl Db {
    /// Up to `limit` marks of deleted threads that are still to be taken off the text of their pages, in an
    /// order of their own, those after `after`. The pages are not in the trash, nor in a workspace that is
    /// deleted: nothing is written there, and a mark waits until its page is back or gone for good. None is of
    /// a thread that is there: only a thread that is gone has left its mark, whatever is written down.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn marks_left(
        &self,
        after: Option<&MarkLeft>,
        limit: u32,
    ) -> Result<Vec<MarkLeft>, DbError> {
        let after = after.map(|it| (it.body.page_id().0, it.thread.0));
        let (after_page, after_thread) = after.unzip();
        let left = sqlx::query_as(concat!(
            "SELECT l.workspace_id, l.page_id, l.thread_id, l.deleted_by
               FROM comment_marks_left l
               JOIN pages p ON p.workspace_id = l.workspace_id AND p.id = l.page_id AND p.trashed_at IS NULL
               JOIN workspaces w ON w.id = l.workspace_id AND w.deleted_at IS NULL
              WHERE (l.page_id, l.thread_id) > ($1, $2)
                AND NOT EXISTS (SELECT 1 FROM comment_threads t
                                 WHERE t.workspace_id = l.workspace_id AND t.id = l.thread_id AND ",
            there!("t"),
            ") ORDER BY l.page_id, l.thread_id LIMIT $3",
        ))
        .bind(part::after(after_page))
        .bind(part::after(after_thread))
        .bind(i64::from(limit));
        let left: Vec<(Uuid, Uuid, Uuid, Uuid)> = statement(left.fetch_all(&self.pool)).await?;
        let mark = |(workspace, page, thread, by)| {
            let body = BodyRef::of(WorkspaceId(workspace), PageId(page));
            MarkLeft::of(body, ThreadId(thread), UserId(by))
        };
        Ok(left.into_iter().map(mark).collect())
    }

    /// The room of the page has stored its text without this mark: it is no longer to be taken off. Twice it
    /// does nothing.
    ///
    /// # Errors
    ///
    /// Fails if the query fails. Then it is found again, and taken off a text that does not have it.
    pub async fn mark_taken_off(&self, left: &MarkLeft) -> Result<(), DbError> {
        let gone = sqlx::query(
            "DELETE FROM comment_marks_left WHERE workspace_id = $1 AND page_id = $2 AND thread_id = $3",
        )
        .bind(left.body.workspace_id().0)
        .bind(left.body.page_id().0)
        .bind(left.thread.0);
        statement(gone.execute(&self.pool)).await?;
        Ok(())
    }
}
