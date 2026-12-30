//! Versions of a page that are kept.

use std::time::Duration;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{VersionCause, VersionId};
use zettel_collab::Position;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation_column, seq_column};
use super::json::ContentColumns;
use super::projection::lock_page;
use super::{BodyRef, PageContent, Writer};
use crate::codec::decode;
use crate::steps::in_time;
use crate::write::{Lane, Ready};
use crate::{Db, DbError};

/// How long the `COMMIT` of a version may take to answer.
const COMMIT_LIMIT: Duration = Duration::from_secs(if cfg!(test) { 1 } else { 10 });

/// A version to keep. Its title is the one the page has now, and its authors are those whose edits came
/// since the version before.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewRevision {
    pub at: Position,
    pub cause: VersionCause,
    pub content: PageContent,
}

/// A version that is kept now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Kept {
    pub version: VersionId,
    /// What it is kept for now.
    pub cause: VersionCause,
    /// Why it was kept if it was there already. `None`: it is new.
    pub was: Option<VersionCause>,
}

impl Db {
    /// Takes back that a version was kept, because what it was kept for has not happened. One that somebody has given a
    /// name meanwhile stays, and so does one that a new document rests on.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn forget_revision(
        &self,
        writer: &Writer,
        body: &BodyRef,
        kept: Kept,
    ) -> Result<(), DbError> {
        in_time(async {
            let mut tx = self.body_pool.begin().await?;
            writer.hold(&mut tx).await?;
            let undo = match kept.was {
                None => {
                    "DELETE FROM page_revision
                      WHERE workspace_id = $1 AND page_id = $2 AND id = $3 AND cause = $4 AND name IS NULL"
                }
                Some(VersionCause::Auto) => {
                    "UPDATE page_revision SET cause = 'auto'
                      WHERE workspace_id = $1 AND page_id = $2 AND id = $3 AND cause = $4"
                }
                // It is still the way back from something else.
                Some(
                    VersionCause::BeforeRestore
                    | VersionCause::BeforeReplace
                    | VersionCause::BeforeRestart,
                ) => return Ok(()),
            };
            sqlx::query(undo)
                .bind(body.workspace.0)
                .bind(body.page.0)
                .bind(kept.version.0)
                .bind(kept.cause.as_str())
                .execute(&mut *tx)
                .await?;
            Ok(tx.commit().await?)
        })
        .await
    }

    /// Keeps a version, unless there is one of the same entry already, and returns which one it is. That it is
    /// kept before something happens to the page is remembered also of one that was there. `None`: the page is
    /// gone.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn capture_revision(
        &self,
        writer: &Writer,
        body: &BodyRef,
        revision: &NewRevision,
    ) -> Result<Option<Kept>, DbError> {
        in_time(self.capture_revision_now(writer, body, revision)).await
    }

    async fn capture_revision_now(
        &self,
        writer: &Writer,
        body: &BodyRef,
        revision: &NewRevision,
    ) -> Result<Option<Kept>, DbError> {
        let columns = ContentColumns::of(&revision.content).await?;
        let patience = self.body_pool.options().get_acquire_timeout();
        let place = self
            .places
            .enter(Lane::Bodies, None)?
            .place(patience)
            .await?;
        let mut tx = self.body_pool.begin().await?;
        writer.hold(&mut tx).await?;
        // Or two that keep the same version would both find none.
        if lock_page(&mut tx, body).await?.is_none() {
            return Ok(None);
        }
        let kept = store_revision(&mut tx, body, revision, columns).await?;
        // Whoever replaces the text is told that this is the way back.
        let ready = Ready::make(tx, place).await?;
        let kept_for_good = self.commit_body(ready, COMMIT_LIMIT).await;
        kept_for_good.map_err(|error| match error {
            // Whoever asked has changed nothing yet. If it is there all the same, it is found the next time.
            DbError::OutcomeUnknown(cause) => {
                DbError::Unavailable(cause.context("a version may not be kept"))
            }
            error @ (DbError::Unavailable(_)
            | DbError::Constraint { .. }
            | DbError::Refused(_)
            | DbError::RefusedNamed { .. }
            | DbError::Internal(_)) => error,
        })?;
        Ok(Some(kept))
    }
}

/// Stores a version of a page whose row is locked, unless there is one of the same entry already.
pub(super) async fn store_revision(
    conn: &mut PgConnection,
    body: &BodyRef,
    revision: &NewRevision,
    columns: ContentColumns,
) -> Result<Kept, DbError> {
    if let Some(there) = same_entry(conn, body, revision).await? {
        return Ok(there);
    }
    // By generation and entry, and not by the id: the clock that makes ids may have been set back.
    let kept = sqlx::query_scalar(
        "WITH before AS (
               SELECT generation, seq FROM page_revision
                WHERE workspace_id = $1 AND page_id = $2 AND (generation, seq) < ($3, $4)
                ORDER BY generation DESC, seq DESC LIMIT 1
             ), wrote AS (
               SELECT DISTINCT u.author_id, u.via, u.token_name FROM page_doc_update u
                WHERE u.workspace_id = $1 AND u.page_id = $2 AND u.author_id IS NOT NULL
                  AND (u.generation, u.seq) <= ($3, $4)
                  AND (u.generation, u.seq) > (COALESCE((SELECT generation FROM before), 0),
                                               COALESCE((SELECT seq FROM before), 0))
             ) INSERT INTO page_revision (workspace_id, id, page_id, generation, seq, writer,
                                          schema_version, cause, title, blocks, letters, contributors,
                                          contributor_vias, contributor_tokens)
             SELECT p.workspace_id, uuidv7(), p.id, $3, $4, $5, $6, $7, p.title, $8::jsonb, $9,
                    ARRAY(SELECT author_id FROM wrote ORDER BY author_id, via NULLS FIRST, token_name),
                    ARRAY(SELECT via FROM wrote ORDER BY author_id, via NULLS FIRST, token_name),
                    ARRAY(SELECT token_name FROM wrote ORDER BY author_id, via NULLS FIRST, token_name)
               FROM pages p WHERE p.workspace_id = $1 AND p.id = $2
             RETURNING id",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(revision.at.generation)?)
    .bind(seq_column(revision.at.seq))
    .bind(revision.at.writer.0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .bind(revision.cause.as_str())
    .bind(columns.blocks)
    .bind(decode::<_, i32>(columns.letters)?)
    .fetch_one(conn)
    .await?;
    Ok(Kept {
        version: VersionId(kept),
        cause: revision.cause,
        was: None,
    })
}

/// The version of the same entry, if there is one. Thinning goes by why a version is kept, and that is now the better
/// of two reasons.
async fn same_entry(
    conn: &mut PgConnection,
    body: &BodyRef,
    revision: &NewRevision,
) -> Result<Option<Kept>, DbError> {
    let there: Option<(Uuid, String)> = sqlx::query_as(
        "SELECT id, cause FROM page_revision
          WHERE workspace_id = $1 AND page_id = $2 AND generation = $3 AND seq = $4",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(generation_column(revision.at.generation)?)
    .bind(seq_column(revision.at.seq))
    .fetch_optional(&mut *conn)
    .await?;
    let Some((id, cause)) = there else {
        return Ok(None);
    };
    let was = decode(cause.as_str())?;
    let cause = better(was, revision.cause);
    if cause != was {
        sqlx::query("UPDATE page_revision SET cause = $3 WHERE workspace_id = $1 AND id = $2")
            .bind(body.workspace.0)
            .bind(id)
            .bind(cause.as_str())
            .execute(conn)
            .await?;
    }
    Ok(Some(Kept {
        version: VersionId(id),
        cause,
        was: Some(was),
    }))
}

/// A change that asked for the version may be refused, because the page starts over at that moment, and then takes it
/// [back](Db::forget_revision). The one that makes a new document of the page needs it all the same.
fn better(was: VersionCause, new: VersionCause) -> VersionCause {
    match (was, new) {
        (VersionCause::Auto, new)
        | (
            VersionCause::BeforeRestore | VersionCause::BeforeReplace,
            new @ VersionCause::BeforeRestart,
        ) => new,
        (
            was @ (VersionCause::BeforeRestore | VersionCause::BeforeReplace),
            VersionCause::Auto | VersionCause::BeforeRestore | VersionCause::BeforeReplace,
        )
        | (was @ VersionCause::BeforeRestart, _) => was,
    }
}
