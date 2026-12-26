//! Whether the bytes of files are there, for whoever looks through all of them.

use futures_util::StreamExt as _;
use sha2::{Digest as _, Sha256};
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{FileId, PageId, WorkspaceId};

use super::store::{BlobRef, BlobStore, ByteRange, CHUNK_BYTES, Sha256Hash};
use crate::codec::decode;
use crate::inspect::Walk;
use crate::{Db, DbError};

/// Bytes that are here whole, as it is written down about them.
#[derive(Debug, Clone)]
pub struct KeptBlob {
    pub blob: BlobRef,
    pub size: u64,
    pub sha256: Sha256Hash,
}

/// What became of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobState {
    Whole,
    Damaged(BlobDamage),
    /// Nobody needed them any more.
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlobDamage {
    /// Some are missing, or there are too many.
    Size,
    /// They are not those that were stored.
    Content,
    /// Postgres cannot read them.
    Unreadable,
}

/// Where people see a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilePlace {
    pub page: PageId,
    pub file: FileId,
}

/// How many places are named of bytes that many files share.
const PLACES: i64 = 20;

#[derive(FromRow)]
struct KeptRow {
    workspace_id: Uuid,
    id: Uuid,
    size_bytes: i64,
    sha256: Vec<u8>,
    kind: String,
}

impl KeptRow {
    fn read(self, db: &Db) -> Result<KeptBlob, DbError> {
        Ok(KeptBlob {
            blob: BlobRef {
                workspace: WorkspaceId(self.workspace_id),
                id: self.id,
                store: BlobStore::of_kind(&self.kind, db)?,
            },
            size: decode(self.size_bytes)?,
            sha256: Sha256Hash(decode(self.sha256.as_slice())?),
        })
    }
}

impl Db {
    /// The bytes of up to `limit` files, the next ones on this way. None at its end. Uploads that have not
    /// ended are left out, and the archive of an import is not.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn next_blobs(&self, walk: &mut Walk, limit: u32) -> Result<Vec<KeptBlob>, DbError> {
        let rows: Vec<KeptRow> = sqlx::query_as(
            "SELECT b.workspace_id, b.id, b.size_bytes, b.sha256, s.kind
               FROM blobs b JOIN blob_stores s ON s.id = b.store_id
              WHERE (b.workspace_id, b.id) > ($1, $2) AND b.workspace_id <= $3 AND b.state <> 'uploading'
              ORDER BY b.workspace_id, b.id LIMIT $4",
        )
        .bind(walk.after.0)
        .bind(walk.after.1)
        .bind(walk.last_workspace)
        .bind(i64::from(limit))
        .fetch_all(&self.pool)
        .await?;
        let last = rows.last().map(|row| (row.workspace_id, row.id));
        walk.after = last.unwrap_or(walk.after);
        rows.into_iter().map(|row| row.read(self)).collect()
    }

    /// Reads all of it, a piece at a time.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_blob(&self, kept: &KeptBlob) -> Result<BlobState, DbError> {
        let found = match self.damage_of_blob(kept).await {
            Ok(None) => return Ok(BlobState::Whole),
            Err(error) if error.is_corruption() => Ok(BlobDamage::Unreadable),
            Ok(Some(damage)) => Ok(damage),
            Err(error) => Err(error),
        };
        // Last, so that bytes which go meanwhile are not taken for damaged ones.
        if self.has_blob(&kept.blob).await? {
            found.map(BlobState::Damaged)
        } else {
            Ok(BlobState::Gone)
        }
    }

    async fn damage_of_blob(&self, kept: &KeptBlob) -> Result<Option<BlobDamage>, DbError> {
        if !self.has_all_chunks(kept).await? {
            return Ok(Some(BlobDamage::Size));
        }
        let all = ByteRange {
            start: 0,
            end: kept.size,
        };
        let mut pieces = kept.blob.store().read(&kept.blob, all);
        let mut hash = Sha256::new();
        while let Some(piece) = pieces.next().await {
            let piece = piece?;
            let hashing = tokio::task::spawn_blocking(move || hash.chain_update(&piece));
            hash = hashing
                .await
                .map_err(|panic| DbError::Internal(panic.into()))?;
        }
        let is_same = Sha256Hash(hash.finalize().into()) == kept.sha256;
        Ok((!is_same).then_some(BlobDamage::Content))
    }

    /// Whether the chunks are those of so many bytes. It reads none of them.
    async fn has_all_chunks(&self, kept: &KeptBlob) -> Result<bool, DbError> {
        let last = kept.size.div_ceil(CHUNK_BYTES as u64);
        let whole = sqlx::query_scalar(
            "SELECT count(*) = $3 AND coalesce(max(seq), -1) = $3 - 1
                AND coalesce(sum(octet_length(data)), 0) = $4
                AND coalesce(bool_and(octet_length(data) = $5 OR seq = $3 - 1), TRUE)
               FROM blob_chunks WHERE workspace_id = $1 AND blob_id = $2",
        );
        let whole = whole
            .bind(kept.blob.workspace.0)
            .bind(kept.blob.id)
            .bind(decode::<_, i64>(last)?)
            .bind(decode::<_, i64>(kept.size)?)
            .bind(decode::<_, i32>(CHUNK_BYTES)?);
        Ok(whole.fetch_one(&self.pool).await?)
    }

    async fn has_blob(&self, blob: &BlobRef) -> Result<bool, DbError> {
        let there = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM blobs WHERE workspace_id = $1 AND id = $2)",
        );
        let there = there.bind(blob.workspace.0).bind(blob.id);
        Ok(there.fetch_one(&self.pool).await?)
    }

    /// Which files have these bytes, 20 at most. The archive of an import is on no page.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn places_of(&self, blob: &BlobRef) -> Result<Vec<FilePlace>, DbError> {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT page_id, id FROM files WHERE workspace_id = $1 AND blob_id = $2 ORDER BY id LIMIT $3",
        )
        .bind(blob.workspace.0)
        .bind(blob.id)
        .bind(PLACES)
        .fetch_all(&self.pool)
        .await?;
        let places = rows.into_iter().map(|(page, file)| FilePlace {
            page: PageId(page),
            file: FileId(file),
        });
        Ok(places.collect())
    }
}
