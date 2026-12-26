//! Room for bytes that are on their way, and what becomes of them when they do not all arrive.

use std::time::Duration;

use sqlx::FromRow;
use time::OffsetDateTime;
use tokio::runtime::Handle;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, WorkspaceId};

use super::store::{BlobRef, BlobStore, CHUNK_BYTES, Stored};
use crate::write::WorkspaceTx;
use crate::{Db, DbError, Refusal};

/// How old bytes are that never became a file when the clean-up takes them. Whoever takes bytes in stops
/// well before that.
pub const DEAD_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// How many of them the clean-up looks up at once.
const LISTED: i64 = 100;

impl Refusal {
    pub const FILE_TOO_LARGE: Self = Self::new(
        ApiErrorCode::PayloadTooLarge,
        "this file is larger than this server takes",
    );

    pub const NO_ROOM: Self = Self::new(
        ApiErrorCode::QuotaExceeded,
        "this workspace has no room for the file",
    );
}

/// Room in a workspace that is taken for bytes on their way. All that was announced counts, whether or not
/// it has come.
///
/// When this is dropped before the bytes have become a file, for whatever reason, they are deleted, and the
/// room is free again. If the server is killed before that, [`Db::drop_dead_uploads`] does it after
/// [`DEAD_AFTER`].
#[derive(Debug)]
pub struct Incoming {
    db: Db,
    blob: BlobRef,
    announced: u64,
}

impl Incoming {
    #[must_use]
    pub fn blob(&self) -> &BlobRef {
        &self.blob
    }

    /// Fails unless exactly what was announced is stored.
    pub(super) async fn check(&self, stored: &Stored) -> Result<(), DbError> {
        let (chunks, size): (i64, i64) = sqlx::query_as(
            "SELECT count(*), coalesce(sum(octet_length(data)), 0) FROM blob_chunks
              WHERE workspace_id = $1 AND blob_id = $2",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id)
        .fetch_one(&self.db.pool)
        .await?;
        let expected = self.announced.div_ceil(CHUNK_BYTES as u64);
        let is_whole = stored.size == self.announced
            && size.unsigned_abs() == self.announced
            && chunks.unsigned_abs() == expected;
        if is_whole {
            Ok(())
        } else {
            let error = anyhow::anyhow!("{size} bytes are stored of {}", self.announced);
            Err(DbError::Internal(error))
        }
    }

    /// Makes these the bytes of `stored`, unless the workspace has the same bytes ready. Then those stay the
    /// ones, and these are given up at once: they take no room from the commit on, as if nobody had had them
    /// before. The statement does the same work in both cases.
    pub(super) async fn settle(
        &self,
        tx: &mut WorkspaceTx,
        stored: &Stored,
    ) -> Result<(), DbError> {
        let settled = sqlx::query(
            "UPDATE blobs b
                SET sha256 = $3, media_type = $4,
                    state = CASE WHEN ready.found THEN 'uploading' ELSE 'ready' END,
                    size_bytes = CASE WHEN ready.found THEN 0 ELSE b.size_bytes END,
                    unused_since = CASE WHEN ready.found THEN now() END
               FROM (SELECT EXISTS (SELECT 1 FROM blobs WHERE workspace_id = $1 AND sha256 = $3
                                                          AND state = 'ready') AS found) AS ready
              WHERE b.workspace_id = $1 AND b.id = $2 AND b.state = 'uploading'
                AND b.unused_since IS NULL",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id)
        .bind(stored.sha256.0.as_slice())
        .bind(stored.media.mime())
        .execute(tx.conn())
        .await?;
        if settled.rows_affected() == 1 {
            Ok(())
        } else {
            let error = anyhow::anyhow!("the clean-up has taken an upload that took too long");
            Err(DbError::Unavailable(error))
        }
    }
}

impl Drop for Incoming {
    fn drop(&mut self) {
        // Outside of the runtime there is nobody to do it now.
        if Handle::try_current().is_err() {
            return;
        }
        let (db, blob) = (self.db.clone(), self.blob.clone());
        self.db.commits.spawn(async move {
            if let Err(error) = give_up(&db, &blob).await {
                tracing::warn!(?error, "an upload that broke off is left to the clean-up");
            }
        });
    }
}

/// Deletes bytes, unless they have become a file.
///
/// The first statement decides: it sees a file that is being made at the same time, or is seen by it. From
/// then on the bytes take no room, and nothing can be made of them, so that they can go piece by piece.
async fn give_up(db: &Db, blob: &BlobRef) -> Result<(), DbError> {
    let given_up = sqlx::query(
        "UPDATE blobs SET unused_since = now(), size_bytes = 0
          WHERE workspace_id = $1 AND id = $2 AND state = 'uploading'",
    )
    .bind(blob.workspace.0)
    .bind(blob.id)
    .execute(&db.pool)
    .await?;
    if given_up.rows_affected() == 0 {
        return Ok(());
    }
    blob.store().delete(blob).await?;
    sqlx::query("DELETE FROM blobs WHERE workspace_id = $1 AND id = $2 AND state = 'uploading'")
        .bind(blob.workspace.0)
        .bind(blob.id)
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// How much one file may have, and how full the workspace is.
#[derive(FromRow)]
struct Room {
    max_file_bytes: i64,
    workspace_quota_bytes: i64,
    used: i64,
    store_id: i16,
    kind: String,
}

/// What everybody who sent the same bytes has counts, although they are stored once: otherwise whoever sends
/// a file would find out, by how much room is left, whether somebody else has it. A copy counts for whoever
/// sent the original, and so not again.
async fn room(tx: &mut WorkspaceTx) -> Result<Room, DbError> {
    let room = sqlx::query_as(
        "SELECT s.max_file_bytes, s.workspace_quota_bytes, d.id AS store_id, d.kind,
                (SELECT coalesce(sum(b.size_bytes), 0)
                   FROM blobs b
                   LEFT JOIN (SELECT DISTINCT blob_id, created_by FROM files WHERE workspace_id = $1) f
                     ON f.blob_id = b.id
                  WHERE b.workspace_id = $1)::bigint AS used
           FROM instance_settings s JOIN blob_stores d ON d.is_default",
    );
    let room = room.bind(tx.scope().workspace_id().0);
    Ok(room.fetch_one(tx.conn()).await?)
}

/// Fails if the workspace has more than it may have. An upload counts from its start, so this is only so if
/// the limit was lowered since.
pub(super) async fn check_room(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    let room = room(tx).await?;
    if room.used > room.workspace_quota_bytes {
        return Err(Refusal::NO_ROOM.into());
    }
    Ok(())
}

impl Db {
    /// Takes room for `announced` bytes, from the moment when `tx` is committed.
    pub(super) async fn take_room(
        &self,
        tx: &mut WorkspaceTx,
        announced: u64,
    ) -> Result<Incoming, DbError> {
        let room = room(tx).await?;
        // A number that is too large for Postgres is too large for every limit.
        let size = i64::try_from(announced).unwrap_or(i64::MAX);
        if size > room.max_file_bytes {
            return Err(Refusal::FILE_TOO_LARGE.into());
        }
        if room.used.saturating_add(size) > room.workspace_quota_bytes {
            return Err(Refusal::NO_ROOM.into());
        }
        let incoming = Incoming {
            db: self.clone(),
            blob: BlobRef {
                workspace: tx.scope().workspace_id(),
                id: Uuid::now_v7(),
                store: BlobStore::of_kind(&room.kind, self)?,
            },
            announced,
        };
        sqlx::query(
            "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes)
             VALUES ($1, $2, $3, 'uploading', $4)",
        )
        .bind(incoming.blob.workspace.0)
        .bind(incoming.blob.id)
        .bind(room.store_id)
        .bind(size)
        .execute(tx.conn())
        .await?;
        Ok(incoming)
    }

    /// Deletes what uploads left behind that broke off more than [`DEAD_AFTER`] ago, and returns how many it
    /// were. One that cannot be deleted does not keep the others.
    ///
    /// # Errors
    ///
    /// Fails if they cannot be listed.
    pub async fn drop_dead_uploads(&self) -> Result<u64, DbError> {
        let mut dropped = 0;
        let mut last = (OffsetDateTime::UNIX_EPOCH, Uuid::nil());
        loop {
            let dead = self.dead_uploads(last).await?;
            for upload in &dead {
                last = (upload.created_at, upload.id);
                let blob = BlobRef {
                    workspace: WorkspaceId(upload.workspace_id),
                    id: upload.id,
                    store: BlobStore::of_kind(&upload.kind, self)?,
                };
                match give_up(self, &blob).await {
                    Ok(()) => dropped += 1,
                    Err(error) => tracing::warn!(?error, "cannot clean up an upload"),
                }
            }
            if dead.len() as u64 != LISTED.unsigned_abs() {
                return Ok(dropped);
            }
        }
    }

    /// The oldest ones after `last`.
    async fn dead_uploads(&self, last: (OffsetDateTime, Uuid)) -> Result<Vec<Dead>, DbError> {
        let dead = sqlx::query_as(
            "SELECT b.workspace_id, b.id, b.created_at, s.kind
               FROM blobs b JOIN blob_stores s ON s.id = b.store_id
              WHERE b.state = 'uploading' AND b.created_at < now() - make_interval(secs => $1)
                AND (b.created_at, b.id) > ($2, $3)
              ORDER BY b.created_at, b.id LIMIT $4",
        );
        Ok(dead
            .bind(DEAD_AFTER.as_secs_f64())
            .bind(last.0)
            .bind(last.1)
            .bind(LISTED)
            .fetch_all(&self.pool)
            .await?)
    }
}

#[derive(FromRow)]
struct Dead {
    workspace_id: Uuid,
    id: Uuid,
    created_at: OffsetDateTime,
    kind: String,
}
