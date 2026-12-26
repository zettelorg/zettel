//! The bytes of blobs that are gone. There can be gigabytes of them, so whoever deletes a workspace, or
//! breaks off an upload, does not wait. A trigger writes down which are left (`dropped_blobs`), in the
//! transaction that deletes the blob, and they go a few at a time, also after a restart.

use sqlx::FromRow;
use uuid::Uuid;

use super::store::BlobStore;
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
    /// Waits until this server has dropped a blob, since this was called the last time.
    pub async fn chunks_dropped(&self) {
        self.chunks_dropped.notified().await;
    }

    /// Deletes the bytes of all blobs that are gone, and returns how many blobs it were. It can be stopped
    /// at any time, and done again.
    ///
    /// # Errors
    ///
    /// Fails if a query does. What is left then goes the next time.
    pub async fn delete_dropped_chunks(&self) -> Result<u64, DbError> {
        let mut deleted = 0;
        loop {
            // Those of one store.
            let dropped: Vec<Dropped> = sqlx::query_as(
                "SELECT d.workspace_id, d.blob_id, s.kind
                   FROM dropped_blobs d JOIN blob_stores s ON s.id = d.store_id
                  WHERE d.store_id = (SELECT min(store_id) FROM dropped_blobs)
                  ORDER BY d.workspace_id, d.blob_id LIMIT $1",
            )
            .bind(LISTED)
            .fetch_all(&self.pool)
            .await?;
            let Some(first) = dropped.first() else {
                return Ok(deleted);
            };
            let store = BlobStore::of_kind(&first.kind, self)?;
            let (workspaces, blobs): (Vec<_>, Vec<_>) = dropped
                .iter()
                .map(|gone| (gone.workspace_id, gone.blob_id))
                .unzip();
            store.delete(&workspaces, &blobs).await?;
            // Last, so that they are looked at again if this ends before.
            sqlx::query(
                "DELETE FROM dropped_blobs WHERE (workspace_id, blob_id) IN
                   (SELECT * FROM unnest($1::uuid[], $2::uuid[]))",
            )
            .bind(&workspaces)
            .bind(&blobs)
            .execute(&self.pool)
            .await?;
            deleted += dropped.len() as u64;
        }
    }
}
