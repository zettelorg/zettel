//! Versions of a page that are kept.

use sqlx::PgConnection;
use zettel_collab::Position;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation_column, in_time, seq_column};
use super::json::ContentColumns;
use super::projection::lock_page;
use super::{BodyRef, PageContent, Writer};
use crate::codec::decode;
use crate::{Db, DbError};

/// Why a version is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RevisionCause {
    /// Some time has passed, or everybody has left.
    Auto,
    /// Before the page gets the content of an older version.
    BeforeRestore,
    /// Before a program replaces what is on the page, or pieces of it.
    BeforeReplace,
    /// Before the page gets a new document.
    BeforeRestart,
}

impl RevisionCause {
    pub const ALL: [Self; 4] = [
        Self::Auto,
        Self::BeforeRestore,
        Self::BeforeReplace,
        Self::BeforeRestart,
    ];

    /// Its word in `page_revision.cause`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::BeforeRestore => "before_restore",
            Self::BeforeReplace => "before_replace",
            Self::BeforeRestart => "before_restart",
        }
    }
}

/// A version to keep. Its title is the one the page has now, and its authors are those whose edits came
/// since the version before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRevision {
    pub at: Position,
    pub cause: RevisionCause,
    pub content: PageContent,
}

impl Db {
    /// Keeps a version, unless there is one of the same entry already.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn capture_revision(
        &self,
        writer: &Writer,
        body: &BodyRef,
        revision: &NewRevision,
    ) -> Result<(), DbError> {
        in_time(self.capture_revision_now(writer, body, revision)).await
    }

    async fn capture_revision_now(
        &self,
        writer: &Writer,
        body: &BodyRef,
        revision: &NewRevision,
    ) -> Result<(), DbError> {
        let columns = ContentColumns::of(&revision.content).await?;
        let mut tx = self.body_pool.begin().await?;
        writer.hold(&mut tx).await?;
        // Or two that keep the same version would both find none.
        if lock_page(&mut tx, body).await?.is_none() {
            return Ok(());
        }
        store_revision(&mut tx, body, revision, columns).await?;
        Ok(tx.commit().await?)
    }
}

/// Stores a version of a page whose row is locked, unless there is one of the same entry already.
pub(super) async fn store_revision(
    conn: &mut PgConnection,
    body: &BodyRef,
    revision: &NewRevision,
    columns: ContentColumns,
) -> Result<(), DbError> {
    // By generation and entry, and not by the id: the clock that makes ids may have been set back.
    sqlx::query(
        "WITH before AS (
               SELECT generation, seq FROM page_revision
                WHERE workspace_id = $1 AND page_id = $2 AND (generation, seq) < ($3, $4)
                ORDER BY generation DESC, seq DESC LIMIT 1
             ), wrote AS (
               SELECT DISTINCT u.author_id FROM page_doc_update u
                WHERE u.workspace_id = $1 AND u.page_id = $2 AND u.author_id IS NOT NULL
                  AND (u.generation, u.seq) <= ($3, $4)
                  AND (u.generation, u.seq) > (COALESCE((SELECT generation FROM before), 0),
                                               COALESCE((SELECT seq FROM before), 0))
             ) INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer,
                                          schema_version, cause, title, blocks, contributors)
             SELECT p.workspace_id, uuidv7(), p.id, $3, $4, $5, $6, $7, p.title, $8::jsonb,
                    ARRAY(SELECT author_id FROM wrote ORDER BY author_id)
               FROM pages p
              WHERE p.workspace_id = $1 AND p.id = $2
                AND NOT EXISTS (SELECT 1 FROM page_revision r
                                 WHERE r.workspace_id = $1 AND r.page_id = $2
                                   AND r.generation = $3 AND r.seq = $4)",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(revision.at.generation)?)
    .bind(seq_column(revision.at.seq))
    .bind(revision.at.writer.0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .bind(revision.cause.as_str())
    .bind(columns.blocks)
    .execute(conn)
    .await?;
    Ok(())
}
