//! The bytes of blobs that are gone. There can be gigabytes of them, so whoever deletes a workspace, or
//! breaks off an upload, does not wait. A trigger writes down which are left (`dropped_blobs`), in the
//! transaction that deletes the blob, and they go a few at a time, also after a restart.
//!
//! **Every chunk has its blob, or its blob is on that list.** So nothing is left that nobody knows of: a blob
//! comes off the list only when its store sees no byte of it.

use sqlx::FromRow;
use uuid::Uuid;

use super::store::{BlobStore, Keys};
use crate::steps::{in_time, statement};
use crate::{Db, DbError};

/// How many blobs are looked at together.
const LISTED: i64 = 100;

#[derive(FromRow)]
struct Dropped {
    workspace_id: Uuid,
    blob_id: Uuid,
    kind: String,
}

impl Db {
    /// Deletes the bytes of all blobs that are gone, and returns how many blobs it has seen the last of. It can be
    /// stopped at any time, and done again, also while another one is at it, or while Postgres still runs the
    /// statement of one that was given up: the store takes a blob off the list only when it sees no byte of it.
    ///
    /// It ends when the list is empty. Until then every round deletes bytes, or takes blobs off the list, or has
    /// waited for somebody else who did.
    ///
    /// # Errors
    ///
    /// Fails if a query does. What is left then is still on the list, and goes the next time.
    pub async fn delete_dropped_chunks(&self) -> Result<u64, DbError> {
        let mut emptied = 0;
        loop {
            // Those of one store.
            let dropped = sqlx::query_as(
                "SELECT d.workspace_id, d.blob_id, s.kind
                   FROM dropped_blobs d JOIN blob_stores s ON s.id = d.store_id
                  WHERE d.store_id = (SELECT min(store_id) FROM dropped_blobs)
                  ORDER BY d.workspace_id, d.blob_id LIMIT $1",
            )
            .bind(LISTED);
            let dropped: Vec<Dropped> = statement(dropped.fetch_all(&self.pool)).await?;
            let Some(first) = dropped.first() else {
                return Ok(emptied);
            };
            let store = BlobStore::of_kind(&first.kind, self)?;
            let mut keys = Keys::default();
            keys.extend(dropped.iter().map(|gone| (gone.workspace_id, gone.blob_id)));
            emptied += in_time(store.delete_part(&keys)).await?;
        }
    }
}
