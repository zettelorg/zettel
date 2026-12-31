//! Which threads stand on words of their page, by what the page has when it is read.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::Block;
use zettel_collab::Position;
use zettel_doc::blocks::{KnownThreads, marked};

use super::read::there;
use crate::body::{BodyRef, generation_column, seq_column};
use crate::{Db, DbError, PageAccess};

/// The threads whose marks the content of a page has, each with the words that carry it.
#[derive(Debug, Default)]
pub(crate) struct Standing {
    threads: Vec<Uuid>,
    quotes: Vec<String>,
}

impl Standing {
    pub(crate) fn of(blocks: &[Block]) -> Self {
        let marked = marked(blocks);
        Self {
            threads: marked.iter().map(|it| it.thread.0).collect(),
            quotes: marked.into_iter().map(|it| it.quote.into()).collect(),
        }
    }
}

/// Says of each thread about words of this page whether words carry its mark in the content at `at`, and which:
/// it stands on them, or it is detached and keeps the words that it had. A thread is never taken away here, so
/// none is lost because its words were deleted, and it stands again when they come back.
///
/// **A mark changes a thread only here, and only a thread of its own page**: the statement takes the threads of
/// the page whose content it is, in the workspace of that page, and nothing else. So the mark of a thread of
/// another page, of another workspace or of no thread at all changes nothing, wherever the document came from
/// and whoever wrote it. A thread whose mark is stored later than `at` is left as it is: this content cannot
/// have it yet.
///
/// Returns whether one of them stands otherwise than whoever shows it was told: it was detached, it stands again, or
/// its words were read for the first time. Letters that are typed into its words are none of these.
pub(crate) async fn store_standing(
    conn: &mut PgConnection,
    (body, at): (&BodyRef, Position),
    standing: Standing,
) -> Result<bool, DbError> {
    let moved: Vec<bool> = sqlx::query_scalar(concat!(
        "UPDATE comment_threads t SET anchor = now.anchor, quote = now.quote
           FROM (SELECT s.id, CASE WHEN m.id IS NULL THEN 'detached' ELSE 'text' END AS anchor,
                        COALESCE(m.quote, s.quote) AS quote
                   FROM comment_threads s
                   LEFT JOIN unnest($5::uuid[], $6::text[]) AS m (id, quote) ON m.id = s.id
                  WHERE s.workspace_id = $1 AND s.page_id = $2 AND s.marked_seq IS NOT NULL
                    AND (s.marked_generation, s.marked_seq) <= ($3, $4)) now
          WHERE t.workspace_id = $1 AND t.page_id = $2 AND t.id = now.id AND ",
        there!("t"),
        " AND (t.anchor, t.quote) IS DISTINCT FROM (now.anchor, now.quote)
          RETURNING old.anchor <> new.anchor OR old.quote IS NULL",
    ))
    .bind(body.workspace_id().0)
    .bind(body.page_id().0)
    .bind(generation_column(at.generation)?)
    .bind(seq_column(at.seq))
    .bind(standing.threads)
    .bind(standing.quotes)
    .fetch_all(conn)
    .await?;
    Ok(moved.contains(&true))
}

impl Db {
    /// The comment threads of a page that are about words of it, for whoever writes its text and may name
    /// them there. One about the whole page has no mark, and one that is not there yet has none that anybody
    /// but its room may write.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn threads_on(&self, page: &PageAccess) -> Result<KnownThreads, DbError> {
        let threads: Vec<Uuid> = sqlx::query_scalar(concat!(
            "SELECT t.id FROM comment_threads t
              WHERE t.workspace_id = $1 AND t.page_id = $2 AND t.marked_seq IS NOT NULL AND ",
            there!("t"),
        ))
        .bind(page.scope().workspace_id().0)
        .bind(page.page_id().0)
        .fetch_all(&self.pool)
        .await?;
        Ok(threads.into_iter().map(zettel_api::ThreadId).collect())
    }
}
