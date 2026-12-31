//! The threads of a page and what was said in them, for somebody who can open the page.

use std::collections::BTreeSet;
use std::slice;

use sqlx::PgExecutor;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, CommentBody, CommentId, CommentNames, NamedInComments, PageId,
    PartOf, Thread, ThreadId, ThreadList, ThreadState, ThreadWithComments, UserId,
};
use zettel_doc::markdown::Names;

use super::rows::{Kept, Row, gather, named, shown};
use super::write::own_comment;
use crate::access::{as_reader, list_of, readable_cte, readable_level};
use crate::body::{names_of_people, titles_of};
use crate::codec::decode;
use crate::tree::{LivePage, PageAccess, part};
use crate::write::WorkspaceTx;
use crate::{Db, DbError, Refusal, Scope};

/// What somebody needs on a page to read its threads and comments. This is the one place that says so: whoever
/// shows a thread or a comment to anybody reads it with `readable_threads!`, which asks for it.
pub const TO_READ_COMMENTS: AccessLevel = AccessLevel::View;

impl Refusal {
    /// Also for a thread of another page.
    pub const NO_THREAD: Self = Self::new(ApiErrorCode::NotFound, "no such thread on this page");

    /// Also for a comment of another thread.
    pub const NO_COMMENT: Self =
        Self::new(ApiErrorCode::NotFound, "no such comment in this thread");
}

/// What a thread is about while it is not there: nothing yet. No `ThreadAnchor` is this word, so a statement
/// that reads such a row for somebody cannot show it.
pub(crate) const PLACING: &str = "placing";

/// Whether the thread `$t` is there. One about a page is, from its first moment. One about words of a page is
/// there once the mark on those words is stored, and stays from then on, whatever becomes of the words. Until
/// then it is the half of a change that is being made (`place.rs`), in a state of its own, and nobody reads
/// it, answers in it or is told of it.
///
/// **Every statement that names `comment_threads`, `comments` or `notifications` says this, or `not_there!`**,
/// by itself or in a macro that is made of one. `crates/db/tests/db/comments/there.rs` reads every source
/// for it, and has the few statements that say neither by name, each with its reason.
macro_rules! there {
    ($t:literal) => {
        concat!($t, ".anchor <> 'placing'")
    };
}
pub(crate) use there;

/// The other threads: about words that are not marked yet, or never will be.
macro_rules! not_there {
    ($t:literal) => {
        concat!($t, ".anchor = 'placing'")
    };
}
pub(crate) use not_there;

/// The threads `t` of the pages `p` of the workspace `$1` on which the caller of [`as_reader`] has the level
/// `$level`, of which `$which` says whether they are there.
macro_rules! threads_on_readable {
    ($level:literal, $which:expr) => {
        concat!(
            "pages p
             JOIN comment_threads t ON t.workspace_id = $1 AND t.page_id = p.id AND ",
            $crate::access::has_level!("p.access_list_id", $level),
            " AND ",
            $which
        )
    };
}
pub(crate) use threads_on_readable;

/// The threads `t` that the caller of [`as_reader`] reads at this moment, each with its page `p`: those of the pages of the workspace `$1` on which they have the level
/// `$level`, which is [`TO_READ_COMMENTS`] for whoever binds it. What they may do there is
/// `readable_level!("p.access_list_id")`.
///
/// This is the one piece of SQL that lets anybody at a thread, and so at a comment. It follows `FROM` in a
/// statement that begins with [`readable_cte`], and gives nothing to somebody who cannot read the page now,
/// whatever they could do before. Nor does it give a thread that is not there yet (`there!`).
macro_rules! readable_threads {
    ($level:literal) => {
        $crate::comments::threads_on_readable!($level, $crate::comments::there!("t"))
    };
}
pub(crate) use readable_threads;

/// The same with each comment `c` of those threads.
macro_rules! readable_comments {
    ($level:literal) => {
        concat!(
            $crate::comments::readable_threads!($level),
            " JOIN comments c ON ",
            $crate::comments::comment_of!("c", "t.page_id", "t.id")
        )
    };
}
pub(crate) use readable_comments;

/// The thread `$thread` of the page `$page` of the workspace `$1`, where `$t` is `comment_threads`, if it is
/// there (`there!`). A thread is of its page, and every statement that reads, changes or deletes one says so in
/// these words.
macro_rules! this_thread {
    ($t:literal, $page:literal, $thread:literal) => {
        concat!(
            $crate::comments::thread_by_page!($t, $page, $thread),
            " AND ",
            $crate::comments::there!($t)
        )
    };
}
pub(crate) use this_thread;

/// The same thread while it is not there yet: only what makes it there, or takes it away again, says so.
macro_rules! unplaced_thread {
    ($t:literal, $page:literal, $thread:literal) => {
        concat!(
            $crate::comments::thread_by_page!($t, $page, $thread),
            " AND ",
            $crate::comments::not_there!($t)
        )
    };
}
pub(crate) use unplaced_thread;

macro_rules! thread_by_page {
    ($t:literal, $page:literal, $thread:literal) => {
        concat!(
            $t,
            ".workspace_id = $1 AND ",
            $t,
            ".page_id = ",
            $page,
            " AND ",
            $t,
            ".id = ",
            $thread
        )
    };
}
pub(crate) use thread_by_page;

/// The comments of the thread `$thread` of the page `$page` of the workspace `$1`, where `$c` is `comments`,
/// if that thread is there (`there!`): a thread that is not there has no comment for anybody. Every statement
/// that reads, changes or deletes a comment by its thread says so in these words.
macro_rules! said_in {
    ($c:literal, $page:literal, $thread:literal) => {
        concat!(
            $crate::comments::comment_of!($c, $page, $thread),
            " AND EXISTS (SELECT 1 FROM comment_threads of_said WHERE of_said.workspace_id = ",
            $c,
            ".workspace_id AND of_said.page_id = ",
            $c,
            ".page_id AND of_said.id = ",
            $c,
            ".thread_id AND ",
            $crate::comments::there!("of_said"),
            ")"
        )
    };
}
pub(crate) use said_in;

/// The same comments, whatever their thread is: for a statement that has said itself which threads it means.
macro_rules! comment_of {
    ($c:literal, $page:literal, $thread:literal) => {
        concat!(
            $c,
            ".workspace_id = $1 AND ",
            $c,
            ".page_id = ",
            $page,
            " AND ",
            $c,
            ".thread_id = ",
            $thread
        )
    };
}
pub(crate) use comment_of;

/// What `rows::SaidRow` reads of a comment `c`.
macro_rules! said_columns {
    () => {
        "c.id, c.author_id, c.via, c.token_name, c.body::text AS body, c.created_at, c.edited_at"
    };
}
pub(crate) use said_columns;

/// Who wrote in a thread of a page before one of its comments, as it is under the lock: at most as many as
/// a thread has comments. The comments of a thread are in the order of their ids, which the one function that
/// writes a comment holds (`add` in `write.rs`). So for a comment that was just written these are all who
/// wrote in the thread, and for an older one that is changed those who wrote before it, and nobody who
/// answered it.
pub(crate) async fn writers_before(
    tx: &mut WorkspaceTx,
    page: &LivePage,
    (thread, comment): (ThreadId, CommentId),
) -> Result<BTreeSet<UserId>, DbError> {
    page.belongs_to(tx)?;
    let writers: Vec<Uuid> = sqlx::query_scalar(concat!(
        "SELECT DISTINCT c.author_id FROM comments c WHERE ",
        said_in!("c", "$2", "$3"),
        " AND c.id < $4",
    ))
    .bind(tx.scope().workspace_id().0)
    .bind(page.page_id().0)
    .bind(thread.0)
    .bind(comment.0)
    .fetch_all(tx.conn())
    .await?;
    Ok(writers.into_iter().map(UserId).collect())
}

/// Threads of the page `$5` with comments of theirs, for the caller of [`as_reader`], if they have the level
/// `$6` on the page: a row for each comment, by thread and then by comment. `$which` says which threads, with
/// values from `$7`, and `$said` which comments of each, where `c.nth` counts them from 1, `c.total` is how
/// many there are, and `c.listed` is `$listed`: the place of a comment among those that were asked for, or 0.
macro_rules! threads_of {
    ($which:literal, $listed:literal, $said:literal) => {
        threads_from!(readable_threads!("$6"), "t.anchor", $which, $listed, $said)
    };
}

/// The same of the threads that `$from` gives, each about what `$anchor` says.
macro_rules! threads_from {
    ($from:expr, $anchor:literal, $which:literal, $listed:literal, $said:literal) => {
        concat!(
            readable_cte!(among list_of!("$5")),
            ", part AS (
               SELECT t.id, t.page_id, ",
            $anchor,
            " AS anchor, t.quote, t.state, t.resolved_by, t.resolved_at,
                      ",
            readable_level!("p.access_list_id"),
            " AS reader
                 FROM ",
            $from,
            "
                WHERE p.workspace_id = $1 AND p.id = $5 AND ",
            $which,
            ")
             SELECT part.id AS thread_id, part.page_id, part.anchor, part.quote, part.state,
                    part.resolved_by, part.resolved_at, part.reader, ",
            said_columns!(),
            ", c.nth, c.total, c.listed
               FROM part
               JOIN LATERAL (
                      SELECT c.*, row_number() OVER (ORDER BY c.id) AS nth, count(*) OVER () AS total,
                             ",
            $listed,
            " AS listed
                        FROM comments c
                       WHERE ",
            comment_of!("c", "part.page_id", "part.id"),
            "
                    ) c ON ",
            $said,
            " ORDER BY part.id, c.id"
        )
    };
}

/// Each thread in the state `$7`, or in any, with its first comment and its last.
const LIST: &str = threads_of!(
    "($7::text IS NULL OR t.state = $7) AND t.id > $8 ORDER BY t.id LIMIT $9",
    "0::bigint",
    "c.nth = 1 OR c.nth = c.total"
);
/// A thread with its first comment, its last, and up to `$9` of those that follow the comment `$8`.
const PART_OF_ONE: &str = threads_of!(
    "t.id = $7",
    "count(*) FILTER (WHERE c.id > $8) OVER (ORDER BY c.id)",
    "c.nth = 1 OR c.nth = c.total OR c.listed BETWEEN 1 AND $9"
);
const ENDS: &str = threads_of!("t.id = $7", "0::bigint", "c.nth = 1 OR c.nth = c.total");
const ONE_COMMENT: &str = threads_of!("t.id = $7", "1::bigint", "c.id = $8");
/// A thread that is not there yet, as it is once its words are marked, for the transaction that has just
/// written it.
const UNPLACED: &str = threads_from!(
    threads_on_readable!("$6", not_there!("t")),
    "'text'",
    "t.id = $7",
    "0::bigint",
    "c.nth = 1 OR c.nth = c.total"
);

/// How many threads of the page `$5` are open, for the caller of [`as_reader`]: none if they do not have the level `$6`
/// on it.
const OPEN: &str = concat!(
    readable_cte!(among list_of!("$5")),
    " SELECT count(*) FROM ",
    readable_threads!("$6"),
    " WHERE p.workspace_id = $1 AND p.id = $5 AND t.state = 'open'"
);

/// A part of the threads of a page, as [`Db::threads_of`] gives it to somebody who goes through all of them.
#[derive(Debug)]
pub struct ThreadPart {
    pub named: NamedInComments,
    pub items: Vec<Thread>,
    /// After which thread the next part begins, if there is one.
    pub next: Option<ThreadId>,
}

/// The threads of a page that somebody asks for.
#[derive(Debug, Clone, Copy)]
enum Listed {
    In(ThreadState),
    /// The open ones and the resolved ones together.
    InAnyState,
}

/// Which comments of a thread somebody asks for.
#[derive(Debug, Clone, Copy)]
pub(super) enum Said {
    /// Those that follow a comment, or the first ones, and one more than fit in a part, which tells whether
    /// the thread goes on. With the first and the last of the thread.
    Part(PartOf<ThreadWithComments>),
    /// The first and the last, which is what a [`zettel_api::Thread`] has.
    BothEnds,
    /// The same of a thread that is not there yet. Only whoever has just written it asks so, in its own
    /// transaction: nobody else can see such a row, and nobody gets it before it is there.
    BothEndsUnplaced,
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
    let rows = |sql| {
        as_reader::<Row>(sql, scope)
            .bind(page.0)
            .bind(TO_READ_COMMENTS.as_i16())
            .bind(thread.0)
    };
    let rows = match said {
        Said::Part(wanted) => rows(PART_OF_ONE)
            .bind(part::after(wanted.after.map(|comment| comment.0)))
            .bind(part::limit(wanted.limit)),
        Said::BothEnds => rows(ENDS),
        Said::BothEndsUnplaced => rows(UNPLACED),
        Said::Only(comment) => rows(ONE_COMMENT).bind(comment.0),
    };
    Ok(gather(rows.fetch_all(conn).await?)?.pop())
}

/// What these people and pages are called, as the caller may know it in this transaction.
pub(super) async fn names_of(
    tx: &mut WorkspaceTx,
    scope: &Scope,
    CommentNames { people, pages }: &CommentNames,
) -> Result<Names, DbError> {
    Ok(Names {
        pages: titles_of(tx.conn(), scope, pages).await?,
        people: names_of_people(tx.conn(), scope, people).await?,
    })
}

impl Db {
    /// Says what a page is to somebody who found no thread on it: nothing if they may not read what is said
    /// about it, live or in the trash.
    async fn page_with_comments(&self, scope: &Scope, page: PageId) -> Result<(), DbError> {
        let access = self.page_access(scope, page, TO_READ_COMMENTS);
        access.await.map(drop)
    }

    /// One part of the list of a page's threads, oldest first, as the caller reads them now. The statement
    /// gives a thread only to somebody who reads the page, so the list is empty for everybody else, as it is
    /// for a page without threads. This is the one place that lists threads.
    async fn listed(
        &self,
        scope: &Scope,
        page: PageId,
        which: Listed,
        wanted: PartOf<ThreadList>,
    ) -> Result<ThreadPart, DbError> {
        let state = match which {
            Listed::In(state) => Some(state.as_str()),
            Listed::InAnyState => None,
        };
        let rows = as_reader::<Row>(LIST, scope)
            .bind(page.0)
            .bind(TO_READ_COMMENTS.as_i16())
            .bind(state)
            .bind(part::after(wanted.after.map(|thread| thread.0)))
            .bind(part::limit(wanted.limit));
        let threads = gather(rows.fetch_all(&self.pool).await?)?;
        let (threads, next) = part::cut(threads, wanted.limit, |thread| thread.id);
        let names = self.names_in(scope, &threads).await?;
        let items = threads.iter().map(|thread| thread.thread(&names));
        Ok(ThreadPart {
            named: shown(&names),
            items: items.collect::<Result<_, _>>()?,
            next,
        })
    }

    /// How many threads of a page are open, as far as the caller reads them now.
    async fn open_threads(&self, scope: &Scope, page: PageId) -> Result<u32, DbError> {
        let (open,): (i64,) = as_reader(OPEN, scope)
            .bind(page.0)
            .bind(TO_READ_COMMENTS.as_i16())
            .fetch_one(&self.pool)
            .await?;
        decode(open)
    }

    /// The threads of a page that are in this state, oldest first: a part of them, with how many are open.
    /// Each has its first comment and its last.
    ///
    /// The statement is asked first, and by itself it gives a thread only to somebody who reads the page.
    /// Whoever gets none is then told what the page is to them, so nobody is let in by that second question.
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
        wanted: PartOf<ThreadList>,
    ) -> Result<ThreadList, DbError> {
        let listed = self.listed(scope, page, Listed::In(state), wanted);
        let (part, open_threads) = tokio::try_join!(listed, self.open_threads(scope, page))?;
        if part.items.is_empty() {
            self.page_with_comments(scope, page).await?;
        }
        let ThreadPart { named, items, next } = part;
        Ok(ThreadList {
            open_threads,
            named,
            items,
            next,
        })
    }

    /// The threads of a page in any state, oldest first, for somebody who has the page open and goes through
    /// all of it, as an export does: a part of them.
    ///
    /// It is the list of [`Db::threads`], by the same statement, and what `page` was when it was asked for
    /// lets nobody in: the statement asks again who reads. The first part costs that one statement, whatever
    /// it finds: whoever cannot read the page any more gets an empty one, as for a page without threads, and
    /// is not told which of the two it is. Only whoever goes on after a thread and finds nothing is told what
    /// the page is to them, so that a list never ends early for somebody who lost the page on the way.
    ///
    /// # Errors
    ///
    /// After a thread, as for [`Db::threads`]. Otherwise fails if a query fails.
    pub async fn threads_of(
        &self,
        page: &PageAccess,
        wanted: PartOf<ThreadList>,
    ) -> Result<ThreadPart, DbError> {
        let (scope, page) = (page.scope(), page.page_id());
        let part = self.listed(scope, page, Listed::InAnyState, wanted).await?;
        if wanted.after.is_some() && part.items.is_empty() {
            self.page_with_comments(scope, page).await?;
        }
        Ok(part)
    }

    /// A thread of a page with its comments, oldest first: a part of them.
    ///
    /// As in [`Db::threads`], the statement decides by itself who gets the thread.
    ///
    /// # Errors
    ///
    /// As for [`Db::threads`], and [`Refusal::NO_THREAD`].
    pub async fn thread(
        &self,
        scope: &Scope,
        (page, thread): (PageId, ThreadId),
        wanted: PartOf<ThreadWithComments>,
    ) -> Result<ThreadWithComments, DbError> {
        let said = Said::Part(wanted);
        let Some(mut found) = thread_of(&self.pool, scope, (page, thread), said).await? else {
            self.page_with_comments(scope, page).await?;
            return Err(Refusal::NO_THREAD.into());
        };
        let next = found.cut(wanted.limit);
        let names = self.names_in(scope, slice::from_ref(&found)).await?;
        Ok(ThreadWithComments {
            thread: found.thread(&names)?,
            named: shown(&names),
            items: found.comments(&names),
            next,
        })
    }

    /// What a comment says at this moment, for whoever is about to change it, and may: whoever may not learns that before
    /// anything about their new words. [`Db::change_comment`] asks again under the lock. Nothing for one that is damaged.
    ///
    /// # Errors
    ///
    /// As for [`Db::change_comment`].
    pub async fn comment_body(
        &self,
        scope: &Scope,
        (page, thread, comment): (PageId, ThreadId, CommentId),
    ) -> Result<Option<CommentBody>, DbError> {
        self.page_to_comment(scope, page).await?;
        own_comment(&self.pool, scope, (page, thread, comment)).await
    }

    /// What the people and the pages of these threads are called, as far as the caller may know.
    async fn names_in(&self, scope: &Scope, threads: &[Kept]) -> Result<Names, DbError> {
        let named = named(threads);
        self.names(scope, &named.pages, &named.people).await
    }
}
