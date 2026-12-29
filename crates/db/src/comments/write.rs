//! Starting threads, answering in them, and changing and deleting what was said.
//!
//! Only the functions here write `comment_threads` and `comments`, and each holds the lock of the workspace. So
//! a thread has a comment at all times: [`Db::create_thread`] writes both, and [`Db::delete_comment`] takes the
//! thread away with its last one.
//!
//! A thread is of its page and a comment of its thread. Every statement that looks one up, changes it or
//! deletes it says so itself, in the words of `this_thread!` and `said_in!`, which the reads use as well.

use std::slice;

use anyhow::anyhow;
use sqlx::postgres::PgQueryResult;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, Comment, CommentBody, CommentId, Made, NewThread, PageId, Thread,
    ThreadAnchor, ThreadId, ThreadState, ThreadTarget, UserId, WIRE_LIMITS,
};

use super::place::LeftInText;
use super::read::{Said, people_of, said_in, this_thread, thread_of};
use super::rows::read_body;
use super::told::{Written, tell_people};
use crate::approval::{CommentDeed, NewComment, Whose};
use crate::body::BodyRef;
use crate::codec::decode;
use crate::inbox::{Gone, forget};
use crate::tree::{LivePage, announce_changed};
use crate::write::{WorkspaceTx, retry};
use crate::{Clock, Db, DbError, PageAccess, Refusal, Scope, WorkspaceAudit};

const TOO_MANY_THREADS: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a page has at most 2000 comment threads",
);

const NOT_ABOUT_A_PAGE: &str = "a thread about words of a page is made with its mark";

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

/// A body as it is stored. It is in its one form and within its limits by its type, so nothing is judged here.
pub(super) fn to_store(body: &CommentBody) -> Result<String, DbError> {
    serde_json::to_string(body).map_err(|error| DbError::Internal(error.into()))
}

/// Refuses a count that has reached its limit.
fn room(count: i64, limit: usize, full: Refusal) -> Result<(), DbError> {
    if usize::try_from(count).is_ok_and(|count| count < limit) {
        Ok(())
    } else {
        Err(full.into())
    }
}

/// Refuses a page that has as many threads as a page may have. Those that are not there yet count: each is on
/// its way to be there.
pub(super) async fn room_for_thread(tx: &mut WorkspaceTx, page: &LivePage) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let threads: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM comment_threads WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .fetch_one(tx.conn())
    .await?;
    room(threads, WIRE_LIMITS.page_threads, TOO_MANY_THREADS)
}

/// A thread of a page as it is under the lock: its state, how many comments it has, and what would be left of
/// it in the text of the page if it went now.
async fn thread_on(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
) -> Result<(ThreadState, i64, LeftInText), DbError> {
    page.belongs_to(tx)?;
    let found: Option<(String, i64, bool)> = sqlx::query_as(concat!(
        "SELECT t.state, (SELECT count(*) FROM comments c WHERE ",
        said_in!("c", "$2", "$3"),
        "), t.marked_seq IS NOT NULL FROM comment_threads t WHERE ",
        this_thread!("t", "$2", "$3"),
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .fetch_optional(tx.conn())
    .await?;
    let (state, comments, is_marked) = found.ok_or(Refusal::NO_THREAD)?;
    let left = match is_marked {
        true => LeftInText::Mark {
            body: BodyRef::found(tx.scope(), page.page_id()),
            thread,
        },
        false => LeftInText::Nothing,
    };
    Ok((decode(state.as_str())?, comments, left))
}

/// Who wrote a comment of a thread, and what it says if that can be read, under the lock.
async fn comment_in(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
) -> Result<(UserId, Option<CommentBody>), DbError> {
    page.belongs_to(tx)?;
    let found: Option<(Uuid, String)> = sqlx::query_as(concat!(
        "SELECT c.author_id, c.body::text FROM comments c WHERE ",
        said_in!("c", "$2", "$3"),
        " AND c.id = $4",
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .bind(comment.0)
    .fetch_optional(tx.conn())
    .await?;
    let (author, body) = found.ok_or(Refusal::NO_COMMENT)?;
    Ok((UserId(author), read_body(&body)))
}

/// Refuses to go on unless a statement changed the one row that was looked up before it.
fn one_row(done: &PgQueryResult) -> Result<(), DbError> {
    if done.rows_affected() == 1 {
        Ok(())
    } else {
        Err(vanished())
    }
}

/// Takes one comment of a thread away, and what people were told of it.
async fn remove_comment(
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

/// Takes a thread of a page away, and its comments with it, and what people were told of them.
async fn remove_thread(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
) -> Result<(), DbError> {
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
    one_row(&gone)
}

/// Writes down a new comment of the caller in a thread, with the program that they came by, and returns its
/// id. The only statement that makes a comment, and the only place that makes the id of one.
///
/// **Within a thread a later comment has the greater id.** The order in which a thread is shown is that of
/// its ids, and so is who wrote before a comment, by which people are told of it. The id is made here, under
/// the lock of the workspace, after the newest one that the thread has at this moment
/// ([`CommentId::after`]): a clock that is behind what is stored changes neither.
pub(super) async fn add(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
    body: &str,
    clock: Clock,
) -> Result<CommentId, DbError> {
    page.belongs_to(tx)?;
    let newest: Option<Uuid> = sqlx::query_scalar(concat!(
        "SELECT c.id FROM comments c WHERE ",
        said_in!("c", "$2", "$3"),
        " ORDER BY c.id DESC LIMIT 1",
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .fetch_optional(tx.conn())
    .await?;
    let comment = CommentId::after(newest.map(CommentId), clock.now())
        .ok_or_else(|| DbError::Internal(anyhow!("no id is left after the newest of a thread")))?;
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
    Ok(comment)
}

pub(super) fn vanished() -> DbError {
    DbError::Internal(anyhow!(
        "what was just read or written about a page is not there"
    ))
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

    /// Starts a thread about a page with its first comment, for whoever may comment there. One about words of
    /// the page is started with [`Db::place_thread`], and is an error here.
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
        let anchor = match &new.target {
            ThreadTarget::Page => ThreadAnchor::Page,
            // Its rows are written with the mark on its words, and not without: `Db::place_thread`.
            ThreadTarget::Text { .. } => return Err(DbError::Internal(anyhow!(NOT_ABOUT_A_PAGE))),
        };
        let body = to_store(&new.text)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        room_for_thread(&mut tx, &live).await?;
        let thread = ThreadId::generate();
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
        let comment = add(&mut tx, &live, thread, &body, self.clock).await?;
        let says = &new.text;
        let wrote = Written::Said { says };
        let told = tell_people(&mut tx, &live, (thread, comment), wrote).await?;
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
        says: &CommentBody,
    ) -> Result<Comment, DbError> {
        let body = to_store(says)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let (state, comments, _) = thread_on(&mut tx, &live, thread).await?;
        match state {
            ThreadState::Open => {}
            ThreadState::Resolved => return Err(RESOLVED.into()),
        }
        room(comments, WIRE_LIMITS.thread_comments, TOO_MANY_COMMENTS)?;
        let comment = add(&mut tx, &live, thread, &body, self.clock).await?;
        let wrote = Written::Said { says };
        let told = tell_people(&mut tx, &live, (thread, comment), wrote).await?;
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
        let json = to_store(body)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let (author, before) = comment_in(&mut tx, &live, (thread, comment)).await?;
        if author != scope.user_id() {
            return Err(NOT_THE_AUTHOR.into());
        }
        // What could not be read is said anew by any words.
        if before.as_ref() == Some(body) {
            return comment_now(&mut tx, (page, thread), comment).await;
        }
        let through = scope.through();
        // The words are those of this program from now on, or of no program.
        let changed = sqlx::query(concat!(
            "UPDATE comments c
                SET body = $5::jsonb, edited_at = now(), via = $6,
                    token_name = (SELECT name FROM api_tokens WHERE workspace_id = $1 AND id = $7)
              WHERE ",
            said_in!("c", "$2", "$3"),
            " AND c.id = $4",
        ))
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(thread.0)
        .bind(comment.0)
        .bind(json)
        .bind(through.map(|it| it.via.as_str()))
        .bind(through.map(|it| it.token.0))
        .execute(tx.conn())
        .await?;
        one_row(&changed)?;
        let wrote = Written::Changed {
            before: before.as_ref(),
            says: body,
        };
        let told = tell_people(&mut tx, &live, (thread, comment), wrote).await?;
        tx.tell_comments(&live, CommentDeed::Change { told })
            .await?;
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
        let (state, _, _) = thread_on(&mut tx, &live, thread).await?;
        if state == to {
            return thread_now(&mut tx, (page, thread)).await;
        }
        let resolver = match to {
            ThreadState::Open => None,
            ThreadState::Resolved => Some(scope.user_id().0),
        };
        let changed = sqlx::query(concat!(
            "UPDATE comment_threads t
                SET state = $4, resolved_by = $5,
                    resolved_at = CASE WHEN $5::uuid IS NULL THEN NULL ELSE now() END
              WHERE ",
            this_thread!("t", "$2", "$3"),
        ))
        .bind(scope.workspace_id().0)
        .bind(page.0)
        .bind(thread.0)
        .bind(to.as_str())
        .bind(resolver)
        .execute(tx.conn())
        .await?;
        one_row(&changed)?;
        tx.tell_comments(&live, CommentDeed::SetThread(to)).await?;
        let changed = thread_now(&mut tx, (page, thread)).await?;
        commit_on(tx, &live).await?;
        Ok(changed)
    }

    /// Deletes a comment: one's own for whoever may comment on the page, and anybody's with full access to it,
    /// which is written to the log. The thread goes with its last comment, and then the answer says whether
    /// its mark is to be taken off the text.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`; [`Refusal::NO_COMMENT`]; and
    /// `forbidden` for a comment of somebody else without full access. Otherwise fails if a query fails.
    pub async fn delete_comment(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
    ) -> Result<LeftInText, DbError> {
        retry(|| self.delete_comment_once(scope, (page, thread, comment))).await
    }

    async fn delete_comment_once(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
    ) -> Result<LeftInText, DbError> {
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
        let (_, comments, left) = thread_on(&mut tx, &live, thread).await?;
        tx.tell_comments(&live, CommentDeed::DeleteComment(whose))
            .await?;
        // A thread has a comment at all times, so it goes with its last one.
        let left = if comments > 1 {
            remove_comment(&mut tx, &live, (thread, comment)).await?;
            LeftInText::Nothing
        } else {
            remove_thread(&mut tx, &live, thread).await?;
            left
        };
        match whose {
            Whose::Own => {}
            Whose::Another => tx.audit(&WorkspaceAudit::CommentRemoved { page }).await?,
        }
        commit_on(tx, &live).await?;
        Ok(left)
    }

    /// Deletes a thread with all of its comments, for whoever has full access to the page. It is written to
    /// the log. The answer says whether its mark is to be taken off the text.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `full`, and [`Refusal::NO_THREAD`]. Otherwise
    /// fails if a query fails.
    pub async fn delete_thread(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
    ) -> Result<LeftInText, DbError> {
        retry(|| self.delete_thread_once(scope, (page, thread))).await
    }

    async fn delete_thread_once(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
    ) -> Result<LeftInText, DbError> {
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Full).await?;
        let (_, comments, left) = thread_on(&mut tx, &live, thread).await?;
        let comments = decode(comments)?;
        tx.tell_comments(&live, CommentDeed::DeleteThread { comments })
            .await?;
        remove_thread(&mut tx, &live, thread).await?;
        tx.audit(&WorkspaceAudit::ThreadRemoved { page }).await?;
        commit_on(tx, &live).await?;
        Ok(left)
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
