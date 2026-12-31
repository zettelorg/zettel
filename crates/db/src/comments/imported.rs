//! Threads that come with the pages of an import.
//!
//! Whoever imports them has written them here: nobody else can be made to have said something by a file. They are there
//! from the first moment, with the page and the marks in its first document, so nothing is placed and nothing is
//! confirmed. **Nobody is told of them**: what was said somewhere else, mostly long ago, is no news.

use anyhow::anyhow;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{CommentBody, CommentId, PageId, ThreadAnchor, ThreadId, ThreadState};
use zettel_collab::LogSeq;

use super::write::to_store;
use crate::body::{FIRST, generation_column, seq_column};
use crate::imports::PastTime;
use crate::write::WorkspaceTx;
use crate::{Clock, DbError};

/// A thread of a page that is made with it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedThread {
    /// As the first document of the page names it, if it is about words.
    pub id: ThreadId,
    pub anchor: ThreadAnchor,
    /// `None` if it is open.
    pub resolved: Option<(ResolvedBy, PastTime)>,
    /// At least one, oldest first.
    pub comments: Vec<ImportedComment>,
}

/// Who has resolved a thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedBy {
    /// Whoever imports it.
    Importer,
    /// Somebody whom this workspace does not know.
    Another,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedComment {
    pub body: CommentBody,
    pub created_at: PastTime,
    pub edited_at: Option<PastTime>,
}

/// The columns of several threads.
#[derive(Debug, Default)]
struct Threads {
    ids: Vec<Uuid>,
    pages: Vec<Uuid>,
    anchors: Vec<&'static str>,
    is_marked: Vec<bool>,
    quotes: Vec<Option<String>>,
    states: Vec<&'static str>,
    resolved_by: Vec<Option<Uuid>>,
    resolved_at: Vec<Option<OffsetDateTime>>,
    created_at: Vec<OffsetDateTime>,
}

/// The columns of several comments.
#[derive(Debug, Default)]
struct Comments {
    ids: Vec<Uuid>,
    pages: Vec<Uuid>,
    threads: Vec<Uuid>,
    bodies: Vec<String>,
    created_at: Vec<OffsetDateTime>,
    edited_at: Vec<Option<OffsetDateTime>>,
}

impl Threads {
    fn add(
        &mut self,
        page: PageId,
        thread: &ImportedThread,
        importer: Uuid,
    ) -> Result<(), DbError> {
        let first = thread.comments.first();
        let first = first.ok_or_else(|| DbError::Internal(anyhow!("a thread has no comment")))?;
        let quote = match &thread.anchor {
            ThreadAnchor::Page => None,
            ThreadAnchor::Text { quote } | ThreadAnchor::Detached { quote } => quote.as_ref(),
        };
        let state = match thread.resolved {
            None => ThreadState::Open,
            Some(_) => ThreadState::Resolved,
        };
        self.ids.push(thread.id.0);
        self.pages.push(page.0);
        self.anchors.push(thread.anchor.kind());
        self.is_marked.push(thread.anchor != ThreadAnchor::Page);
        self.quotes
            .push(quote.map(|quote| quote.as_str().to_owned()));
        self.states.push(state.as_str());
        self.resolved_by.push(match thread.resolved {
            Some((ResolvedBy::Importer, _)) => Some(importer),
            Some((ResolvedBy::Another, _)) | None => None,
        });
        self.resolved_at
            .push(thread.resolved.map(|(_, at)| at.column()));
        self.created_at.push(first.created_at.column());
        Ok(())
    }
}

impl Comments {
    /// Within a thread a later comment has the greater id, as everywhere else.
    fn add(&mut self, page: PageId, thread: &ImportedThread, clock: Clock) -> Result<(), DbError> {
        let mut newest = None;
        for comment in &thread.comments {
            let id = CommentId::after(newest, clock.now());
            newest = id;
            let id = id.ok_or_else(|| DbError::Internal(anyhow!("no id is left for a comment")))?;
            self.ids.push(id.0);
            self.pages.push(page.0);
            self.threads.push(thread.id.0);
            self.bodies.push(to_store(&comment.body)?);
            self.created_at.push(comment.created_at.column());
            self.edited_at.push(comment.edited_at.map(PastTime::column));
        }
        Ok(())
    }
}

/// Writes the threads of pages that were made in the same transaction, in the name of whoever imports them.
pub(crate) async fn put_imported_threads(
    tx: &mut WorkspaceTx,
    pages: &[(PageId, &[ImportedThread])],
    clock: Clock,
) -> Result<(), DbError> {
    let importer = tx.scope().user_id().0;
    let (mut threads, mut comments) = (Threads::default(), Comments::default());
    for (page, thread) in pages
        .iter()
        .flat_map(|(page, threads)| threads.iter().map(|thread| (*page, thread)))
    {
        threads.add(page, thread, importer)?;
        comments.add(page, thread, clock)?;
    }
    if threads.ids.is_empty() {
        return Ok(());
    }
    sqlx::query(
        "INSERT INTO comment_threads (workspace_id, id, page_id, anchor, marked_generation, marked_seq, quote, state,
                                      resolved_by, resolved_at, created_by, created_at)
         SELECT $1, new.id, new.page_id, new.anchor, CASE WHEN new.is_marked THEN $11 END,
                CASE WHEN new.is_marked THEN $12 END, new.quote, new.state, new.resolved_by,
                new.resolved_at, $2,
                new.created_at
           FROM unnest($3::uuid[], $4::uuid[], $5::text[], $6::boolean[], $7::text[], $8::text[], $9::uuid[],
                       $10::timestamptz[], $13::timestamptz[])
                  AS new (id, page_id, anchor, is_marked, quote, state, resolved_by, resolved_at, created_at)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(importer)
    .bind(threads.ids)
    .bind(threads.pages)
    .bind(threads.anchors)
    .bind(threads.is_marked)
    .bind(threads.quotes)
    .bind(threads.states)
    .bind(threads.resolved_by)
    .bind(threads.resolved_at)
    .bind(generation_column(FIRST)?)
    .bind(seq_column(LogSeq::START))
    .bind(threads.created_at)
    .execute(tx.conn())
    .await?;
    sqlx::query(
        "INSERT INTO comments (workspace_id, id, page_id, thread_id, author_id, body, created_at, edited_at)
         SELECT $1, new.id, new.page_id, new.thread_id, $2, new.body::jsonb, new.created_at,
                new.edited_at
           FROM unnest($3::uuid[], $4::uuid[], $5::uuid[], $6::text[], $7::timestamptz[], $8::timestamptz[])
                  AS new (id, page_id, thread_id, body, created_at, edited_at)",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(importer)
    .bind(comments.ids)
    .bind(comments.pages)
    .bind(comments.threads)
    .bind(comments.bodies)
    .bind(comments.created_at)
    .bind(comments.edited_at)
    .execute(tx.conn())
    .await?;
    Ok(())
}
