//! Starting threads, answering in them, and changing and deleting what was said.
//!
//! Whoever writes a thread that is there, or what is said in one, does so here and holds the lock of the
//! workspace. So a thread has a comment at all times: [`Db::create_thread`] writes both, and
//! [`Db::delete_comment`] takes the thread away with its last one. A thread about words begins in `place.rs`,
//! where it is not there yet: its rows are written under the same lock, and the save that stores its mark makes
//! it be there without it.
//!
//! A thread is of its page and a comment of its thread. Every statement that looks one up, changes it or
//! deletes it says so itself, in the words of `this_thread!` and `said_in!`, which the reads use as well.

use std::slice;
use std::sync::LazyLock;

use anyhow::anyhow;
use sqlx::PgExecutor;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, ChangedComment, Comment, CommentBody, CommentId, CommentSaid, Made,
    PageId, Thread, ThreadAnchor, ThreadId, ThreadState, UserId, WIRE_LIMITS,
};

use super::gone::{LeftInText, MarkLeft, one_row, remove_comment, remove_thread};
use super::read::{Said, comment_of, names_of, said_in, there, this_thread, thread_of};
use super::rows::{named, read_body, told};
use super::told::{Written, tell_people};
use crate::body::BodyRef;
use crate::codec::decode;
use crate::search::touch_search;
use crate::tree::{LivePage, announce_changed};
use crate::write::{WorkspaceTx, retry};
use crate::{Clock, Db, DbError, PageAccess, Refusal, Scope, WorkspaceAudit};

/// Whose comment somebody deletes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Whose {
    Own,
    /// It takes full access to the page, and is written to the log.
    Another,
}

/// The words of a limit, with the number that the limit is.
static TOO_MANY_THREADS: LazyLock<String> = LazyLock::new(|| {
    let most = WIRE_LIMITS.page_threads;
    format!("a page has at most {most} comment threads")
});

static TOO_MANY_COMMENTS: LazyLock<String> = LazyLock::new(|| {
    let most = WIRE_LIMITS.thread_comments;
    format!("a thread has at most {most} comments")
});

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

/// Refuses a count that has reached its limit, in the words of that limit.
fn room(count: i64, limit: usize, full: &'static LazyLock<String>) -> Result<(), DbError> {
    if usize::try_from(count).is_ok_and(|count| count < limit) {
        Ok(())
    } else {
        Err(Refusal::new(ApiErrorCode::Conflict, full.as_str()).into())
    }
}

/// Refuses a page that has as many threads as a page may have: those that are there, and `on_their_way`, the
/// ones that this server is making beside this one. A row that is neither is nobody's, and takes no room.
pub(super) async fn room_for_thread(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    on_their_way: usize,
) -> Result<(), DbError> {
    page.belongs_to(tx)?;
    let threads: i64 = sqlx::query_scalar(concat!(
        "SELECT count(*) FROM comment_threads t WHERE t.workspace_id = $1 AND t.page_id = $2 AND ",
        there!("t"),
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .fetch_one(tx.conn())
    .await?;
    let on_their_way = i64::try_from(on_their_way).unwrap_or(i64::MAX);
    let threads = threads.saturating_add(on_their_way);
    room(threads, WIRE_LIMITS.page_threads, &TOO_MANY_THREADS)
}

/// A thread of a page as it is under the lock.
struct ThreadNow {
    state: ThreadState,
    comments: i64,
    /// What would be left of it in the text of the page if it went now.
    left: LeftInText,
}

/// A thread of a page that is there, as it is under the lock. Whatever is done to a thread begins here, and what is done
/// to a comment with [`comment_in`].
async fn thread_on(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    thread: ThreadId,
) -> Result<ThreadNow, DbError> {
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
        true => {
            let body = BodyRef::found(tx.scope(), page.page_id());
            LeftInText::Mark(MarkLeft::of(body, thread, tx.scope().user_id()))
        }
        false => LeftInText::Nothing,
    };
    Ok(ThreadNow {
        state: decode(state.as_str())?,
        comments,
        left,
    })
}

/// Who wrote a comment of a thread, and what it says if that can be read. The caller has looked at the page.
async fn comment_in(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    (page, thread, comment): (PageId, ThreadId, CommentId),
) -> Result<(UserId, Option<CommentBody>), DbError> {
    // A row for the thread, with nothing in it if the comment is not there.
    let found: Option<(Option<Uuid>, Option<String>)> = sqlx::query_as(concat!(
        "SELECT c.author_id, c.body::text FROM comment_threads t LEFT JOIN comments c ON ",
        comment_of!("c", "t.page_id", "t.id"),
        " AND c.id = $4 WHERE ",
        this_thread!("t", "$2", "$3"),
    ))
    .bind(scope.workspace_id().0)
    .bind(page.0)
    .bind(thread.0)
    .bind(comment.0)
    .fetch_optional(conn)
    .await?;
    let (author, body) = found.ok_or(Refusal::NO_THREAD)?;
    let (author, body) = author.zip(body).ok_or(Refusal::NO_COMMENT)?;
    Ok((UserId(author), read_body(&body)))
}

/// What a comment of the caller says, if that can be read. The one place that says who may change a comment on a page
/// where they may comment: asked before the new words are judged, and again under the lock.
///
/// # Errors
///
/// [`Refusal::NO_THREAD`], [`Refusal::NO_COMMENT`], and `forbidden` for a comment of somebody else. Otherwise fails if the
/// query fails.
pub(super) async fn own_comment(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    at: (PageId, ThreadId, CommentId),
) -> Result<Option<CommentBody>, DbError> {
    let (author, body) = comment_in(conn, scope, at).await?;
    if author != scope.user_id() {
        return Err(NOT_THE_AUTHOR.into());
    }
    Ok(body)
}

/// Writes down a new comment of the caller in a thread, with the program that they came by, and returns its
/// id. The only statement that makes a comment, and the only place that makes the id of one, but for the threads that
/// come with a new page of an import (`imported.rs`).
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
    let names = names_of(tx, &scope, &named(slice::from_ref(&found))).await?;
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
    let names = names_of(tx, &scope, &named(slice::from_ref(&found))).await?;
    found.comments(&names).pop().ok_or_else(vanished)
}

/// What a comment said until now, for whoever changes it.
async fn said_before(
    tx: &mut WorkspaceTx,
    body: Option<&CommentBody>,
) -> Result<CommentSaid, DbError> {
    let scope = tx.scope().clone();
    let named = body.map(CommentBody::named).unwrap_or_default();
    Ok(told(body, &names_of(tx, &scope, &named).await?))
}

/// The last step of every change to the comments of a page: whoever reads the page hears that it has changed, and search
/// reads it again, because a page is found by what people say about it.
async fn commit_on(mut tx: WorkspaceTx, page: &LivePage) -> Result<(), DbError> {
    page.belongs_to(&tx)?;
    touch_search(&mut tx, &[page.page_id()]).await?;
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
    /// the page is started with [`Db::place_thread`]: its rows are written with the mark on its words, and not without.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`, and `conflict` if the page has 2,000
    /// threads. Otherwise fails if a query fails.
    pub async fn create_thread(
        &self,
        scope: &Scope,
        page: PageId,
        says: &CommentBody,
    ) -> Result<Thread, DbError> {
        retry(|| self.create_thread_once(scope, page, says)).await
    }

    async fn create_thread_once(
        &self,
        scope: &Scope,
        page: PageId,
        says: &CommentBody,
    ) -> Result<Thread, DbError> {
        let body = to_store(says)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let on_their_way = self.placings.on_their_way(page, None);
        room_for_thread(&mut tx, &live, on_their_way).await?;
        let thread = ThreadId::generate();
        sqlx::query(
            "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, created_by)
             VALUES ($1, $2, $3, $4, $5)",
        )
        .bind(scope.workspace_id().0)
        .bind(thread.0)
        .bind(page.0)
        .bind(ThreadAnchor::Page.kind())
        .bind(scope.user_id().0)
        .execute(tx.conn())
        .await?;
        let comment = add(&mut tx, &live, thread, &body, self.clock).await?;
        let wrote = Written::Said { says };
        tell_people(&mut tx, &live, (thread, comment), wrote).await?;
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
        let now = thread_on(&mut tx, &live, thread).await?;
        match now.state {
            ThreadState::Open => {}
            ThreadState::Resolved => return Err(RESOLVED.into()),
        }
        room(
            now.comments,
            WIRE_LIMITS.thread_comments,
            &TOO_MANY_COMMENTS,
        )?;
        let comment = add(&mut tx, &live, thread, &body, self.clock).await?;
        let wrote = Written::Said { says };
        tell_people(&mut tx, &live, (thread, comment), wrote).await?;
        tx.tell_made(Made::Comment {
            comment_id: comment,
        });
        let made = comment_now(&mut tx, (page, thread), comment).await?;
        commit_on(tx, &live).await?;
        Ok(made)
    }

    /// Has a comment say something else, for whoever wrote it and may still comment on the page. The same
    /// words again change nothing. The answer has what it said before too.
    ///
    /// # Errors
    ///
    /// As for `WorkspaceTx::live_page`, where the caller needs `comment`; [`Refusal::NO_THREAD`];
    /// [`Refusal::NO_COMMENT`]; and `forbidden` for a comment of somebody else. Otherwise fails if a query fails.
    pub async fn change_comment(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
        body: &CommentBody,
    ) -> Result<ChangedComment, DbError> {
        retry(|| self.change_comment_once(scope, (page, thread, comment), body)).await
    }

    async fn change_comment_once(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
        body: &CommentBody,
    ) -> Result<ChangedComment, DbError> {
        let json = to_store(body)?;
        let mut tx = self.write_in(scope).await?;
        let live = tx.live_page(page, AccessLevel::Comment).await?;
        let before = own_comment(tx.conn(), scope, (page, thread, comment)).await?;
        let was = said_before(&mut tx, before.as_ref()).await?;
        // What could not be read is said anew by any words.
        if before.as_ref() == Some(body) {
            let comment = comment_now(&mut tx, (page, thread), comment).await?;
            return Ok(ChangedComment { comment, was });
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
        tell_people(&mut tx, &live, (thread, comment), wrote).await?;
        let comment = comment_now(&mut tx, (page, thread), comment).await?;
        commit_on(tx, &live).await?;
        Ok(ChangedComment { comment, was })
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
        if thread_on(&mut tx, &live, thread).await?.state == to {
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
        let now = thread_on(&mut tx, &live, thread).await?;
        let (author, _) = comment_in(tx.conn(), scope, (page, thread, comment)).await?;
        let whose = if author == scope.user_id() {
            Whose::Own
        } else if live.level() >= AccessLevel::Full {
            Whose::Another
        } else {
            return Err(NEITHER_AUTHOR_NOR_FULL.into());
        };
        // A thread has a comment at all times, so it goes with its last one.
        let left = if now.comments > 1 {
            remove_comment(&mut tx, &live, (thread, comment)).await?;
            LeftInText::Nothing
        } else {
            remove_thread(&mut tx, &live, thread, now.left).await?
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
        let now = thread_on(&mut tx, &live, thread).await?;
        let left = remove_thread(&mut tx, &live, thread, now.left).await?;
        tx.audit(&WorkspaceAudit::ThreadRemoved { page }).await?;
        commit_on(tx, &live).await?;
        Ok(left)
    }
}

#[cfg(test)]
#[path = "write_tests.rs"]
mod tests;
