//! Giving a page a new document.

use sqlx::{Connection as _, FromRow, PgConnection};
use uuid::Uuid;
use zettel_collab::{Generation, LogEntry, LogSeq, Position, StartOverReason};
use zettel_doc::engine::Snapshot;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation, generation_column, in_time, seq_column};
use super::json::ContentColumns;
use super::projection::{date_page, lock_page, store_content};
use super::{BodyRef, PageContent, Writer, notes};
use crate::codec::decode;
use crate::error::is_corrupted;
use crate::{Db, DbError, WorkspaceSignal};

/// The first document of a page, or of a new generation, and what is in it.
#[derive(Debug, Clone)]
pub struct NewBody {
    pub snapshot: Snapshot,
    pub content: PageContent,
}

/// Why a page gets a new document, and which state it takes the place of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Restart {
    /// The room asks for it. `from` is the last entry.
    Room {
        reason: StartOverReason,
        from: Position,
    },
    /// A person recovers a page whose document cannot be read. What is stored of it is kept, its log too.
    Recovery { damaged: Generation },
}

/// The document that is stored now, with its row locked.
#[derive(FromRow)]
struct CurrentRow {
    generation: i32,
    snapshot_seq: i64,
    snapshot_writer: Uuid,
    is_damaged: bool,
}

impl Db {
    /// Stores a new document under the next generation, with its projection, and announces it. Returns its
    /// first position, or `None` if the page is not in the state that `restart` names any more. A room may
    /// not start over while text waits to be put back.
    ///
    /// Such text of a damaged page goes along to the new document, whose room puts it back.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn start_over(
        &self,
        writer: &Writer,
        body: &BodyRef,
        restart: Restart,
        new: &NewBody,
    ) -> Result<Option<Position>, DbError> {
        in_time(self.start_over_now(writer, body, restart, new)).await
    }

    async fn start_over_now(
        &self,
        writer: &Writer,
        body: &BodyRef,
        restart: Restart,
        new: &NewBody,
    ) -> Result<Option<Position>, DbError> {
        let columns = ContentColumns::of(&new.content).await?;
        let mut tx = self.write_apart(body.workspace).await?;
        writer.hold(tx.conn()).await?;
        let Some(page) = lock_page(tx.conn(), body).await? else {
            return Ok(None);
        };
        let Some(current) = current(tx.conn(), body).await? else {
            return Ok(None);
        };
        if !current.is(tx.conn(), body, restart).await? {
            return Ok(None);
        }
        let next = current.generation + 1;
        match restart {
            Restart::Room { reason, .. } => {
                tracing::info!(page = %body.page.0, ?reason, "a page starts over");
            }
            Restart::Recovery { .. } => {
                keep_damaged(tx.conn(), body).await?;
                notes::carry_over(tx.conn(), (body, current.generation, next)).await?;
            }
        }
        let at = replace_document(tx.conn(), (writer, body, next), new).await?;
        let stored = store_content(tx.conn(), (body, at), &new.content, columns).await?;
        if let Some(changes) = stored {
            date_page(tx.conn(), body, at, changes).await?;
        }
        tx.signal(WorkspaceSignal::BodyProjected(body.page));
        self.commit_and_tell(tx, body, Some(page)).await?;
        Ok(Some(at))
    }
}

/// Waits for a save that is being stored.
async fn current(conn: &mut PgConnection, body: &BodyRef) -> Result<Option<CurrentRow>, DbError> {
    let current = sqlx::query_as(
        "SELECT generation, snapshot_seq, snapshot_writer, damage IS NOT NULL AS is_damaged
           FROM page_doc WHERE workspace_id = $1 AND page_id = $2 FOR NO KEY UPDATE",
    );
    let current = current.bind(body.workspace.0).bind(body.page.0);
    Ok(current.fetch_optional(conn).await?)
}

impl CurrentRow {
    /// Whether this is the state that the new document was made from.
    async fn is(
        &self,
        conn: &mut PgConnection,
        body: &BodyRef,
        restart: Restart,
    ) -> Result<bool, DbError> {
        let from = match restart {
            Restart::Recovery { damaged } => {
                return Ok(self.is_damaged && self.generation == generation_column(damaged)?);
            }
            Restart::Room { from, .. } => from,
        };
        if self.is_damaged || self.generation != generation_column(from.generation)? {
            return Ok(false);
        }
        // Read after the lock was taken, so an entry that was saved while this waited is among them.
        let (last, has_notes): (Option<(i64, Uuid)>, bool) = (
            sqlx::query_as(
                "SELECT seq, writer FROM page_doc_update
                  WHERE workspace_id = $1 AND page_id = $2 AND generation = $3
                  ORDER BY seq DESC LIMIT 1",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .bind(self.generation)
            .fetch_optional(&mut *conn)
            .await?,
            sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM page_doc_unseen
                  WHERE workspace_id = $1 AND page_id = $2 AND generation = $3)",
            )
            .bind(body.workspace.0)
            .bind(body.page.0)
            .bind(self.generation)
            .fetch_one(conn)
            .await?,
        );
        let snapshot = (self.snapshot_seq, self.snapshot_writer);
        let last = last.filter(|(seq, _)| *seq > self.snapshot_seq);
        let from = (seq_column(from.seq), from.writer.0);
        Ok(!has_notes && last.unwrap_or(snapshot) == from)
    }
}

/// Keeps what is stored of a document that cannot be read. Its log rows stay where they are, whatever their
/// age.
async fn keep_damaged(conn: &mut PgConnection, body: &BodyRef) -> Result<(), DbError> {
    let mut attempt = conn.begin().await?;
    let kept = sqlx::query(
        "INSERT INTO page_doc_damaged (workspace_id, page_id, generation, snapshot, snapshot_seq, damage)
         SELECT workspace_id, page_id, generation, snapshot, snapshot_seq, damage
           FROM page_doc WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .execute(&mut *attempt)
    .await;
    match kept {
        Ok(_) => return Ok(attempt.commit().await?),
        Err(error) if is_corrupted(&error) => attempt.rollback().await?,
        Err(error) => return Err(error.into()),
    }
    // Postgres has lost the snapshot itself, and the page has to be recovered all the same.
    sqlx::query(
        "INSERT INTO page_doc_damaged (workspace_id, page_id, generation, snapshot, snapshot_seq, damage)
         SELECT workspace_id, page_id, generation, '', snapshot_seq, damage
           FROM page_doc WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .execute(conn)
    .await?;
    Ok(())
}

async fn replace_document(
    conn: &mut PgConnection,
    (writer, body, next): (&Writer, &BodyRef, i32),
    new: &NewBody,
) -> Result<Position, DbError> {
    let start = LogEntry {
        seq: LogSeq::START,
        writer: writer.epoch(),
    };
    sqlx::query(
        "UPDATE page_doc
            SET generation = $3, snapshot = $4, snapshot_seq = 0, snapshot_writer = $5,
                schema_version = $6, damage = NULL
          WHERE workspace_id = $1 AND page_id = $2",
    )
    .bind(body.workspace.0)
    .bind(body.page.0)
    .bind(next)
    .bind(new.snapshot.as_bytes())
    .bind(start.writer.0)
    .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
    .execute(conn)
    .await?;
    Ok(Position::new(generation(next)?, start))
}
