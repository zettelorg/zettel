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

/// How many bytes have to come in a second. Whoever takes them in gives up on a client that is slower.
pub const LEAST_SPEED: u32 = 16 * 1024;

/// When the clean-up takes bytes that never became a file: so long after they would all have come at
/// [`LEAST_SPEED`].
pub const DEAD_AFTER: Duration = Duration::from_secs(24 * 60 * 60);

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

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

    /// For an upload whose workspace is gone, or that took so long that the clean-up has taken it.
    pub const UPLOAD_ENDED: Self = Self::new(
        ApiErrorCode::Conflict,
        "this upload was ended, send the file again",
    );
}

/// Room in a workspace that is taken for bytes on their way. All that was announced counts, whether or not
/// it has come.
///
/// When this is dropped before the bytes have become a file, for whatever reason, the room is free again as soon
/// as the database can be reached. If the server is killed before that, [`Db::drop_dead_uploads`] does it
/// after [`DEAD_AFTER`].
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
    /// ones, count for this upload as well, and these are dropped. Both statements are always sent, so that
    /// nobody can tell by the time it takes.
    pub(super) async fn settle(
        &self,
        tx: &mut WorkspaceTx,
        stored: &Stored,
    ) -> Result<(), DbError> {
        let sha256 = stored.sha256.0.as_slice();
        let made = sqlx::query(
            "UPDATE blobs SET state = 'ready', sha256 = $3, media_type = $4
              WHERE workspace_id = $1 AND id = $2 AND state = 'uploading'
                AND NOT EXISTS (SELECT 1 FROM blobs WHERE workspace_id = $1 AND sha256 = $3
                                                      AND state = 'ready')",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id)
        .bind(sha256)
        .bind(stored.media.mime())
        .execute(tx.conn())
        .await?;
        let joined = sqlx::query(
            "WITH own AS (DELETE FROM blobs WHERE workspace_id = $1 AND id = $2 AND state = 'uploading'
                          RETURNING charged_bytes)
             UPDATE blobs b SET charged_bytes = b.charged_bytes + own.charged_bytes FROM own
              WHERE b.workspace_id = $1 AND b.sha256 = $3 AND b.state = 'ready'",
        )
        .bind(self.blob.workspace.0)
        .bind(self.blob.id)
        .bind(sha256)
        .execute(tx.conn())
        .await?;
        if made.rows_affected() + joined.rows_affected() == 1 {
            Ok(())
        } else {
            Err(Refusal::UPLOAD_ENDED.into())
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
            if let Err(error) = give_up_for_sure(&db, &blob).await {
                tracing::warn!(?error, "an upload that broke off is left to the clean-up");
            }
        });
    }
}

/// Tries until the database is back: the room of an upload must not stay taken because the database was
/// gone at the moment when the upload broke off, which is likely why it did.
async fn give_up_for_sure(db: &Db, blob: &BlobRef) -> Result<(), DbError> {
    loop {
        match give_up(db, blob).await {
            // Until the server stops.
            Err(DbError::Unavailable(_)) if !db.commits.is_closed() => {
                tokio::time::sleep(TRY_AGAIN).await;
            }
            done => return done,
        }
    }
}

/// Drops a blob, unless it has become a file. Its room is free at once, and its bytes go later. Whoever makes
/// a file of it at the same time is either seen by this statement or sees that it is gone.
async fn give_up(db: &Db, blob: &BlobRef) -> Result<(), DbError> {
    sqlx::query("DELETE FROM blobs WHERE workspace_id = $1 AND id = $2 AND state = 'uploading'")
        .bind(blob.workspace.0)
        .bind(blob.id)
        .execute(&db.pool)
        .await?;
    // Also if there was none: it may have been dropped because the workspace had the same bytes.
    db.chunks_dropped.notify_one();
    Ok(())
}

/// How much there may be, compared with what there is. None of it takes longer when there are more files.
#[derive(FromRow)]
struct Room {
    is_too_large: bool,
    is_full: bool,
    store_id: i16,
    kind: String,
}

/// Whether there is room for `more` bytes. `None` if there are no more, but some that were counted before.
async fn room(tx: &mut WorkspaceTx, more: Option<i64>) -> Result<Room, DbError> {
    let room = sqlx::query_as(
        "SELECT coalesce($2 > s.max_file_bytes, FALSE) AS is_too_large,
                coalesce((SELECT charged_bytes FROM workspace_storage WHERE workspace_id = $1), 0)
                  + CASE WHEN $2 IS NULL THEN 0 ELSE storage_charge(least($2, s.max_file_bytes)) END
                  > s.workspace_quota_bytes AS is_full,
                d.id AS store_id, d.kind
           FROM instance_settings s JOIN blob_stores d ON d.is_default",
    );
    let room = room.bind(tx.scope().workspace_id().0).bind(more);
    Ok(room.fetch_one(tx.conn()).await?)
}

/// Fails if the workspace has more than it may have. An upload counts from its start, so this is only so if
/// the limit was lowered since.
pub(super) async fn check_room(tx: &mut WorkspaceTx) -> Result<(), DbError> {
    if room(tx, None).await?.is_full {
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
        // A number that is too large for Postgres is too large for every limit.
        let size = i64::try_from(announced).unwrap_or(i64::MAX);
        let room = room(tx, Some(size)).await?;
        if room.is_too_large {
            return Err(Refusal::FILE_TOO_LARGE.into());
        }
        if room.is_full {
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
            "INSERT INTO blobs (workspace_id, id, store_id, state, size_bytes, charged_bytes)
             VALUES ($1, $2, $3, 'uploading', $4, storage_charge($4))",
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
              WHERE b.state = 'uploading' AND b.created_at < now() - make_interval(secs => $1 + b.size_bytes / $5)
                AND (b.created_at, b.id) > ($2, $3)
              ORDER BY b.created_at, b.id LIMIT $4",
        );
        Ok(dead
            .bind(DEAD_AFTER.as_secs_f64())
            .bind(last.0)
            .bind(last.1)
            .bind(LISTED)
            .bind(f64::from(LEAST_SPEED))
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
