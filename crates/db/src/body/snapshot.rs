//! Making the log shorter.

use zettel_collab::{Generation, LogEntry, LogSeq};
use zettel_doc::engine::Snapshot;
use zettel_doc::schema::DOC_SCHEMA_VERSION;

use super::column::{generation_column, seq_column};
use super::{BodyRef, Writer};
use crate::codec::decode;
use crate::steps::in_time;
use crate::{Db, DbError};

/// A document that was made from the stored snapshot and the log after it.
#[derive(Debug, Clone)]
pub struct NewSnapshot {
    pub generation: Generation,
    /// Where the stored snapshot ends that it was made from.
    pub replaces: LogSeq,
    /// The last entry that is in it.
    pub through: LogEntry,
    pub snapshot: Snapshot,
}

impl Db {
    /// Stores a snapshot in the place of the one it was made from. The rows that it holds stay in the log,
    /// for browsers that come back. `false`: another one was stored meanwhile, or the page has started
    /// over or is damaged.
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn store_snapshot(
        &self,
        writer: &Writer,
        body: &BodyRef,
        new: &NewSnapshot,
    ) -> Result<bool, DbError> {
        in_time(self.store_snapshot_now(writer, body, new)).await
    }

    async fn store_snapshot_now(
        &self,
        writer: &Writer,
        body: &BodyRef,
        new: &NewSnapshot,
    ) -> Result<bool, DbError> {
        let mut tx = self.body_pool.begin().await?;
        writer.hold(&mut tx).await?;
        // That the last entry is there, and later than the old snapshot, is certain if the caller has read
        // the body. A snapshot that says more than is in it would lose the rows after it for good.
        let stored = sqlx::query(
            "UPDATE page_doc d
                SET snapshot = $5, snapshot_seq = $6, snapshot_writer = $7, schema_version = $8
              WHERE d.workspace_id = $1 AND d.page_id = $2 AND d.generation = $3
                AND d.snapshot_seq = $4 AND $4 < $6 AND d.damage IS NULL
                AND EXISTS (SELECT 1 FROM page_doc_update u
                             WHERE u.workspace_id = $1 AND u.page_id = $2 AND u.generation = $3
                               AND u.seq = $6 AND u.writer = $7)",
        )
        .bind(body.workspace.0)
        .bind(body.page.0)
        .bind(generation_column(new.generation)?)
        .bind(seq_column(new.replaces))
        .bind(new.snapshot.as_bytes())
        .bind(seq_column(new.through.seq))
        .bind(new.through.writer.0)
        .bind(decode::<_, i32>(DOC_SCHEMA_VERSION)?)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        Ok(stored.rows_affected() == 1)
    }
}
