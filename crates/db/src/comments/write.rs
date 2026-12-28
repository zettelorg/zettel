//! Starting threads, answering in them, and changing and deleting what was said.
//!
//! Only the functions here write `comment_threads` and `comments`, and each holds the lock of the workspace. So
//! a thread has a comment at all times: [`Db::create_thread`] writes both, and [`Db::delete_comment`] takes the
//! thread away with its last one.

use std::slice;

use anyhow::anyhow;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, Comment, CommentBody, CommentId, Made, NewThread, PageId, Thread,
    ThreadAnchor, ThreadId, ThreadState, ThreadTarget, UserId, WIRE_LIMITS,
};
use zettel_doc::blocks::canonical_line;

use super::read::{Said, people_of, thread_of};
use super::rows::read_body;
use super::told::{Written, tell_people};
use crate::approval::{CommentDeed, NewComment, Whose};
use crate::codec::decode;
use crate::tree::{LivePage, announce_changed};
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, PageAccess, Refusal, Scope, WorkspaceAudit};

const TOO_MANY_THREADS: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a page has at most 2000 comment threads",
);

const TOO_MANY_COMMENTS: Refusal =
    Refusal::new(ApiErrorCode::Conflict, "a thread has at most 100 comments");

const RESOLVED: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this thread is resolved: open it again to answer",
);

const NOT_THE_AUTHOR: Refusal = Refusal::new(
    ApiErrorCode::Forbidden,
    "only whoever wrote a comment can change it",
);

const NEITHER_AUTHOR_NOR_FULL: Refusal = Refusal::new(
    ApiErrorCode::Forbidden,
    "only whoever wrote a comment, and whoever has full access to the page, can delete it",
);

/// A body as it is stored: its line in its one form, as JSON.
fn to_store(body: &CommentBody) -> Result<(CommentBody, String), DbError> {
    let body = CommentBody::try_from(canonical_line(body.as_slice()));
    // The one form of a line has no more of anything than the line.
    let body = body.map_err(|error| DbError::Internal(error.into()))?;
    let json = serde_json::to_string(&body).map_err(|error| DbError::Internal(error.into()))?;
    Ok((body, json))
}

/// Refuses a count that has reached its limit.
fn room(count: i64, limit: usize, full: Refusal) -> Result<(), DbError> {
    if usize::try_from(count).is_ok_and(|count| count < limit) {
        Ok(())
    } else {
        Err(full.into())
    }
}

/// A thread of a page as it is under the lock: its state, and how many comments it has.
async fn thread_on(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
) -> Result<(ThreadState, i64), DbError> {
    page.belongs_to(tx)?;
    let found: Option<(String, i64)> = sqlx::query_as(
        "SELECT t.state, (SELECT count(*) FROM comments c
                           WHERE c.workspace_id = $1 AND c.page_id = $2 AND c.thread_id = $3)
           FROM comment_threads t WHERE t.workspace_id = $1 AND t.page_id = $2 AND t.id = $3",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .fetch_optional(tx.conn())
    .await?;
    let (state, comments) = found.ok_or(Refusal::NO_THREAD)?;
    Ok((decode(state.as_str())?, comments))
}

/// Who wrote a comment of a thread, and what it says, under the lock.
async fn comment_in(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
) -> Result<(UserId, CommentBody), DbError> {
    page.belongs_to(tx)?;
    let found: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT author_id, body::text FROM comments
          WHERE workspace_id = $1 AND page_id = $2 AND thread_id = $3 AND id = $4",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .bind(comment.0)
    .fetch_optional(tx.conn())
    .await?;
    let (author, body) = found.ok_or(Refusal::NO_COMMENT)?;
    Ok((UserId(author), read_body(&body)?))
}

/// Writes down a new comment of the caller, with the program that they came by.
async fn add(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
    body: &str,
) -> Result<(), DbError> {
    let through = tx.scope().through();
    sqlx::query(
        "INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, via, token_name, body)
         VALUES ($1, $2, $3, $4, $5, $6,
                 (SELECT name FROM api_tokens WHERE workspace_id = $1 AND id = $7), $8::jsonb)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(comment.0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .bind(tx.scope().user_id().0)
    .bind(through.map(|it| it.via.as_str()))
    .bind(through.map(|it| it.token.0))
    .bind(body)
    .execute(tx.conn())
    .await?;
    Ok(())
}

fn vanished() -> DbError {
    DbError::Internal(anyhow!("what was just written about a page is not there"))
}

/// A thread as its writer gets it back, before the commit.
async fn thread_now(tx: &mut WorkspaceTx, at: (PageId, ThreadId)) -> Result<Thread, DbError> {
    let scope = tx.scope().clone();
    let found = thread_of(tx.conn(), &scope, at, Said::BothEnds).await?;
    let found = found.ok_or_else(vanished)?;
    let names = people_of(tx.conn(), &scope, slice::from_ref(&found)).await?;
    found.thread(&names)
}

/// The same for one comment.
async fn comment_now(
    tx: &mut WorkspaceTx,
    at: (PageId, ThreadId),
    comment: CommentId,
) -> Result<Comment, DbError> {
    let scope = tx.scope().clone();
    let found = thread_of(tx.conn(), &scope, at, Said::Only(comment)).await?;
    let found = found.ok_or_else(vanished)?;
    let names = people_of(tx.conn(), &scope, slice::from_ref(&found)).await?;
    found.comments(&names).pop().ok_or_else(vanished)
}

/// The last step of every change to the comments of a page: whoever reads the page hears that it has changed.
async fn commit_on(mut tx: WorkspaceTx, page: &LivePage) -> Result<(), DbError> {
    page.belongs_to(&tx)?;
    announce_changed(&mut tx, [(page.page_id(), page.list().effective())]);
    tx.commit().await
}

impl Db {
    /// Lets a caller at a page that they want to comment on, before a change that is stored somewhere else
    /// than here: [`Db::create_thread`] and the others ask again under the lock, and need nobody to ask first.
    ///
    /// # Errors
    ///
    /// As for [`Db::text_to_change`], where the caller needs `comment`.
    pub async fn page_to_comment(
        &self,
        scope: &Scope,
        page: PageId,
    ) -> Result<PageAccess, DbError> {
        self.page_to_write(scope, page, AccessLevel::Comment).await
    }

    /// Starts a thread about a page with its first comment, for whoever may comment there.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`, and `conflict` if the page has 2,000
    /// threads. Otherwise fails if a query fails.
    pub async fn create_thread(
        &self,
        scope: &Scope,
        page: PageId,
        new: &NewThread,
    ) -> Result<Thread, DbError> {
        retry(|| self.create_thread_once(scope, page, new)).await
    }

    async fn create_thread_once(
        &self,
        scope: &Scope,
        page: PageId,
        new: &NewThread,
    ) -> Result<Thread, DbError> {
        let (_, body) = to_store(&new.text)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let threads: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM comment_threads WHERE workspace_id = $1 AND page_id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .fetch_one(tx.conn())
        .await?;
        room(threads, WIRE_LIMITS.page_threads, TOO_MANY_THREADS)?;
        let anchor = match new.target {
            ThreadTarget::Page => ThreadAnchor::Page,
        };
        let (thread, comment) = (ThreadId::generate(), CommentId::generate());
        sqlx::query(
            "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(scope.workspace_id().0)
        .bind(thread.0)
        .bind(page.0)
        .bind(anchor.kind())
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        add(&mut tx, &live, (thread, comment), &body).await?;
        let told = tell_people(&tx, &live, (thread, comment), Written::BeganThread).await?;
        let new = NewComment::Thread;
        tx.tell_comments(&live, CommentDeed::Write { new, told })
            .await?;
        tx.tell_made(Made::Thread { thread_id: thread });
        let made = thread_now(&mut tx, (page, thread)).await?;
        commit_on(tx, &live).await?;
        Ok(made)
    }

    /// Answers in a thread of a page, for whoever may comment there.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`; [`Refusal::NO_THREAD`]; and
    /// `conflict` for a thread that is resolved, or has 100 comments. Otherwise fails if a query fails.
    pub async fn add_comment(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
        body: &CommentBody,
    ) -> Result<Comment, DbError> {
        retry(|| self.add_comment_once(scope, (page, thread), body)).await
    }

    async fn add_comment_once(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
        body: &CommentBody,
    ) -> Result<Comment, DbError> {
        let (_, body) = to_store(body)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let (state, comments) = thread_on(&mut tx, &live, thread).await?;
        match state {
            ThreadState::Open => {}
            ThreadState::Resolved => return Err(RESOLVED.into()),
        }
        room(comments, WIRE_LIMITS.thread_comments, TOO_MANY_COMMENTS)?;
        let comment = CommentId::generate();
        add(&mut tx, &live, (thread, comment), &body).await?;
        let told = tell_people(&tx, &live, (thread, comment), Written::Answered).await?;
        let new = NewComment::Answer;
        tx.tell_comments(&live, CommentDeed::Write { new, told })
            .await?;
        tx.tell_made(Made::Comment {
            comment_id: comment,
        });
        let made = comment_now(&mut tx, (page, thread), comment).await?;
        commit_on(tx, &live).await?;
        Ok(made)
    }

    /// Has a comment say something else, for whoever wrote it and may still comment on the page. The same
    /// words again change nothing.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`; [`Refusal::NO_COMMENT`]; and
    /// `forbidden` for a comment of somebody else. Otherwise fails if a query fails.
    pub async fn change_comment(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
        body: &CommentBody,
    ) -> Result<Comment, DbError> {
        retry(|| self.change_comment_once(scope, (page, thread, comment), body)).await
    }

    async fn change_comment_once(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
        body: &CommentBody,
    ) -> Result<Comment, DbError> {
        let (body, json) = to_store(body)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let (author, before) = comment_in(&mut tx, &live, (thread, comment)).await?;
        if author != scope.user_id() {
            return Err(NOT_THE_AUTHOR.into());
        }
        if before == body {
            return comment_now(&mut tx, (page, thread), comment).await;
        }
        let through = scope.through();
        // The words are those of this program from now on, or of no program.
        sqlx::query(
            "UPDATE comments
                SET body = $3::jsonb, edited_at = now(), via = $4,
                    token_name = (SELECT name FROM api_tokens WHERE workspace_id = $1 AND id = $5)
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(comment.0)
        .bind(json)
        .bind(through.map(|it| it.via.as_str()))
        .bind(through.map(|it| it.token.0))
        .execute(tx.conn())
        .await?;
        tell_people(&tx, &live, (thread, comment), Written::Changed).await?;
        tx.tell_comments(&live, CommentDeed::Change).await?;
        let changed = comment_now(&mut tx, (page, thread), comment).await?;
        commit_on(tx, &live).await?;
        Ok(changed)
    }

    /// Resolves a thread or opens it again, for whoever may comment on the page. The state that it has
    /// changes nothing.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`, and [`Refusal::NO_THREAD`].
    /// Otherwise fails if a query fails.
    pub async fn set_thread_state(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
        to: ThreadState,
    ) -> Result<Thread, DbError> {
        retry(|| self.set_thread_state_once(scope, (page, thread), to)).await
    }

    async fn set_thread_state_once(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
        to: ThreadState,
    ) -> Result<Thread, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let (state, _) = thread_on(&mut tx, &live, thread).await?;
        if state == to {
            return thread_now(&mut tx, (page, thread)).await;
        }
        let resolver = match to {
            ThreadState::Open => None,
            ThreadState::Resolved => Some(scope.user_id().0),
        };
        sqlx::query(
            "UPDATE comment_threads
                SET state = $3, resolved_by = $4, resolved_at = CASE WHEN $4::uuid IS NULL THEN NULL ELSE now() END
              WHERE workspace_id = $1 AND id = $2",
        )
        .bind(scope.workspace_id().0)
        .bind(thread.0)
        .bind(to.as_str())
        .bind(resolver)
        .execute(tx.conn())
        .await?;
        tx.tell_comments(&live, CommentDeed::SetThread(to)).await?;
        let changed = thread_now(&mut tx, (page, thread)).await?;
        commit_on(tx, &live).await?;
        Ok(changed)
    }

    /// Deletes a comment: one's own for whoever may comment on the page, and anybody's with full access to it,
    /// which is written to the log. The thread goes with its last comment.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`; [`Refusal::NO_COMMENT`]; and
    /// `forbidden` for a comment of somebody else without full access. Otherwise fails if a query fails.
    pub async fn delete_comment(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
    ) -> Result<(), DbError> {
        retry(|| self.delete_comment_once(scope, (page, thread, comment))).await
    }

    async fn delete_comment_once(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let (author, _) = comment_in(&mut tx, &live, (thread, comment)).await?;
        let whose = if author == scope.user_id() {
            Whose::Own
        } else if live.level() >= AccessLevel::Full {
            Whose::Another
        } else {
            return Err(NEITHER_AUTHOR_NOR_FULL.into());
        };
        let (_, comments) = thread_on(&mut tx, &live, thread).await?;
        tx.tell_comments(&live, CommentDeed::DeleteComment(whose))
            .await?;
        // A thread has a comment at all times, so it goes with its last one.
        let gone = if comments > 1 {
            sqlx::query("DELETE FROM comments WHERE workspace_id = $1 AND id = $2")
                .bind(scope.workspace_id().0)
                .bind(comment.0)
        } else {
            sqlx::query("DELETE FROM comment_threads WHERE workspace_id = $1 AND id = $2")
                .bind(scope.workspace_id().0)
                .bind(thread.0)
        };
        gone.execute(tx.conn()).await?;
        match whose {
            Whose::Own => {}
            Whose::Another => tx.audit(&WorkspaceAudit::CommentRemoved { page }).await?,
        }
        commit_on(tx, &live).await
    }

    /// Deletes a thread with all of its comments, for whoever has full access to the page. It is written to
    /// the log.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `full`, and [`Refusal::NO_THREAD`]. Otherwise
    /// fails if a query fails.
    pub async fn delete_thread(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
    ) -> Result<(), DbError> {
        retry(|| self.delete_thread_once(scope, (page, thread))).await
    }

    async fn delete_thread_once(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Full).await?;
        let (_, comments) = thread_on(&mut tx, &live, thread).await?;
        let comments = decode(comments)?;
        tx.tell_comments(&live, CommentDeed::DeleteThread { comments })
            .await?;
        // Its comments go with it.
        sqlx::query("DELETE FROM comment_threads WHERE workspace_id = $1 AND id = $2")
            .bind(scope.workspace_id().0)
            .bind(thread.0)
            .execute(tx.conn())
            .await?;
        tx.audit(&WorkspaceAudit::ThreadRemoved { page }).await?;
        commit_on(tx, &live).await
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
