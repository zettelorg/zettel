//! The threads of a page and what was said in them, for somebody who can open the page.

use std::slice;

use sqlx::PgExecutor;
use zettel_api::{
    AccessLevel, ApiErrorCode, CommentId, PageId, ThreadId, ThreadList, ThreadState,
    ThreadWithComments,
};
use zettel_doc::markdown::Names;

use super::rows::{Kept, Row, gather, named, shown};
use crate::access::{as_reader, readable_cte};
use crate::body::names_of_people;
use crate::{Db, DbError, Refusal, Scope};

/// What somebody needs on a page to read its threads and comments. This is the one place that says so: every
/// statement that reads them for somebody is made by [`threads_of`], which asks for it.
pub const TO_READ_COMMENTS: AccessLevel = AccessLevel::View;

/// How many threads one part of a list has.
const PART: usize = 50;

impl Refusal {
    /// Also for a thread of another page.
    pub const NO_THREAD: Self = Self::new(ApiErrorCode::NotFound, "no such thread on this page");

    /// Also for a comment of another thread.
    pub const NO_COMMENT: Self =
        Self::new(ApiErrorCode::NotFound, "no such comment in this thread");
}

/// Threads of the page `$5` with comments of theirs, for the caller of [`as_reader`], if they have the level
/// `$6` on the page: a row for each comment, by thread and then by comment. `$which` says which threads, with
/// values from `$7`, and `$said` which comments of each, where `c.nth` counts them from 1 and `c.total` is how
/// many there are.
///
/// It finds nothing for somebody who cannot read the page at this moment, whatever they could do before.
macro_rules! threads_of {
    ($which:literal, $said:literal) => {
        concat!(
            readable_cte!(),
            ", part AS (
               SELECT t.id, t.page_id, t.anchor, t.quote, t.state, t.resolved_by, t.resolved_at,
                      r.level AS reader
                 FROM pages p
                 JOIN readable r ON r.id = p.access_list_id AND r.level >= $6
                 JOIN comment_threads t ON t.workspace_id = $1 AND t.page_id = p.id
                WHERE p.workspace_id = $1 AND p.id = $5 AND ",
            $which,
            ")
             SELECT part.id AS thread_id, part.page_id, part.anchor, part.quote, part.state,
                    part.resolved_by, part.resolved_at, part.reader,
                    c.id, c.author_id, c.via, c.token_name, c.body::text AS body, c.created_at,
                    c.edited_at, c.total
               FROM part
               JOIN LATERAL (
                      SELECT c.*, row_number() OVER (ORDER BY c.id) AS nth, count(*) OVER () AS total
                        FROM comments c
                       WHERE c.workspace_id = $1 AND c.page_id = part.page_id AND c.thread_id = part.id
                    ) c ON ",
            $said,
            " ORDER BY part.id, c.id"
        )
    };
}

/// Each thread with its first comment and its last.
const LIST: &str = threads_of!(
    "t.state = $7 AND ($8::uuid IS NULL OR t.id > $8) ORDER BY t.id LIMIT $9",
    "c.nth = 1 OR c.nth = c.total"
);
const WHOLE: &str = threads_of!("t.id = $7", "TRUE");
const ENDS: &str = threads_of!("t.id = $7", "c.nth = 1 OR c.nth = c.total");
const ONE_COMMENT: &str = threads_of!("t.id = $7", "c.id = $8");

/// Which comments of a thread somebody asks for.
#[derive(Debug, Clone, Copy)]
pub(super) enum Said {
    All,
    /// The first and the last, which is what a [`zettel_api::Thread`] has.
    BothEnds,
    Only(CommentId),
}

/// A thread of a page as the caller may read it now, or `None`: for one that is not there, and for a page
/// that they cannot read.
pub(super) async fn thread_of(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    (page, thread): (PageId, ThreadId),
    said: Said,
) -> Result<Option<Kept>, DbError> {
    let (sql, comment) = match said {
        Said::All => (WHOLE, None),
        Said::BothEnds => (ENDS, None),
        Said::Only(comment) => (ONE_COMMENT, Some(comment)),
    };
    let rows = as_reader::<Row>(sql, scope)
        .bind(page.0)
        .bind(TO_READ_COMMENTS.as_i16())
        .bind(thread.0);
    let rows = match comment {
        Some(comment) => rows.bind(comment.0),
        None => rows,
    };
    Ok(gather(rows.fetch_all(conn).await?)?.pop())
}

/// The names of the people of threads, for an answer that names no page.
pub(super) async fn people_of(
    conn: impl PgExecutor<'_>,
    scope: &Scope,
    threads: &[Kept],
) -> Result<Names, DbError> {
    let people = names_of_people(conn, scope.workspace_id(), &named(threads).people).await?;
    Ok(Names {
        people,
        ..Names::default()
    })
}

impl Db {
    /// Lets a caller at a page to read what is said about it, live or in the trash.
    async fn page_with_comments(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let access = self.page_access(scope, page, TO_READ_COMMENTS);
        access.await.map(drop)
    }

    /// The threads of a page that are in this state, oldest first: the first 50, or those that follow `after`.
    /// Each has its first comment and its last.
    ///
    /// # Errors
    ///
    /// As for [`Db::page_access`], where the caller needs [`TO_READ_COMMENTS`]. Otherwise fails if a query
    /// fails.
    pub async fn threads(
        &self,
        scope: &Scope,
        page: PageId,
        state: ThreadState,
        after: Option<ThreadId>,
    ) -> Result<ThreadList, DbError> {
        let rows = as_reader::<Row>(LIST, scope)
            .bind(page.0)
            .bind(TO_READ_COMMENTS.as_i16())
            .bind(state.as_str())
            .bind(after.map(|thread| thread.0))
            .bind(i64::try_from(PART + 1).map_err(|error| DbError::Internal(error.into()))?);
        let known = self.page_with_comments(scope, page);
        let ((), rows) = tokio::try_join!(known, async { Ok(rows.fetch_all(&self.pool).await?) })?;
        let mut threads = gather(rows)?;
        let next = if threads.len() > PART {
            threads.truncate(PART);
            threads.last().map(|thread| thread.id)
        } else {
            None
        };
        let names = self.names_in(scope, &threads).await?;
        let threads = threads.iter().map(|thread| thread.thread(&names));
        Ok(ThreadList {
            threads: threads.collect::<Result<_, _>>()?,
            next,
            named: shown(&names),
        })
    }

    /// A thread of a page with all of its comments, oldest first.
    ///
    /// # Errors
    ///
    /// As for [`Db::threads`], and [`Refusal::NO_THREAD`].
    pub async fn thread(
        &self,
        scope: &Scope,
        page: PageId,
        thread: ThreadId,
    ) -> Result<ThreadWithComments, DbError> {
        let known = self.page_with_comments(scope, page);
        let found = thread_of(&self.pool, scope, (page, thread), Said::All);
        let ((), found) = tokio::try_join!(known, found)?;
        let found = found.ok_or(Refusal::NO_THREAD)?;
        let names = self.names_in(scope, slice::from_ref(&found)).await?;
        Ok(ThreadWithComments {
            thread: found.thread(&names)?,
            comments: found.comments(&names),
            named: shown(&names),
        })
    }

    /// What the people and the pages of these threads are called, as far as the caller may know.
    async fn names_in(&self, scope: &Scope, threads: &[Kept]) -> Result<Names, DbError> {
        let named = named(threads);
        self.names(scope, &named.pages, &named.people).await
    }
}
