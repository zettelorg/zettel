//! Whether the bytes of files are there, for whoever looks through all of them.

use futures_util::StreamExt as _;
use sha2::{Digest as _, Sha256};
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{FileId, PageId, WorkspaceId};

use super::store::{BlobRef, BlobStore, ByteRange, CHUNK_BYTES, Sha256Hash};
use crate::codec::decode;
use crate::inspect::{Walk, Way, count_blocks, in_block};
use crate::{Db, DbError, is_unreadable};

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

/// A file, and which bytes it has.
#[derive(Debug, Clone, Copy)]
pub struct NamedBlob {
    workspace: Uuid,
    /// As in [`BlobRef::id`].
    pub blob: Uuid,
    pub place: FilePlace,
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

fn place((page, file): (Uuid, Uuid)) -> FilePlace {
    FilePlace {
        page: PageId(page),
        file: FileId(file),
    }
}

impl Db {
    /// The bytes of the next files on this way, up to `limit` of them, or those of one block. `None` at its end. Uploads that have not
    /// ended are left out, and the archive of an import is not.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn next_blobs(
        &self,
        walk: &mut Walk,
        limit: u32,
    ) -> Result<Option<Vec<KeptBlob>>, DbError> {
        if let Way::ByBlock { .. } = walk.way {
            return self.blobs_in_block(walk).await;
        }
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
        let Some(last) = rows.last() else {
            return Ok(None);
        };
        walk.after = (last.workspace_id, last.id);
        let kept = rows.into_iter().map(|row| row.read(self));
        kept.collect::<Result<_, _>>().map(Some)
    }

    async fn blobs_in_block(&self, walk: &mut Walk) -> Result<Option<Vec<KeptBlob>>, DbError> {
        let Some(block) = walk.next_block(self, count_blocks!("blobs")).await? else {
            return Ok(None);
        };
        let rows: Vec<KeptRow> = sqlx::query_as(concat!(
            "SELECT b.workspace_id, b.id, b.size_bytes, b.sha256, s.kind
               FROM blobs b JOIN blob_stores s ON s.id = b.store_id WHERE ",
            in_block!("b.ctid"),
            " AND b.workspace_id BETWEEN $2 AND $3 AND b.state <> 'uploading'"
        ))
        .bind(block)
        .bind(walk.after.0)
        .bind(walk.last_workspace)
        .fetch_all(&self.pool)
        .await?;
        let kept = rows.into_iter().map(|row| row.read(self));
        kept.collect::<Result<_, _>>().map(Some)
    }

    /// Files, a block of them at a time, each with its bytes, as far as those are known here: for whoever looks for
    /// files of which nothing but the name is left.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn next_files(&self, walk: &mut Walk) -> Result<Option<Vec<NamedBlob>>, DbError> {
        let Some(block) = walk.next_block(self, count_blocks!("files")).await? else {
            return Ok(None);
        };
        let rows: Vec<(Uuid, Uuid, Uuid, Uuid)> = sqlx::query_as(concat!(
            "SELECT workspace_id, blob_id, page_id, id FROM files WHERE ",
            in_block!("ctid"),
            " AND workspace_id BETWEEN $2 AND $3"
        ))
        .bind(block)
        .bind(walk.after.0)
        .bind(walk.last_workspace)
        .fetch_all(&self.pool)
        .await?;
        let files = rows.into_iter();
        let files = files.map(|(workspace, blob, page, file)| NamedBlob {
            workspace,
            blob,
            place: place((page, file)),
        });
        Ok(Some(files.collect()))
    }

    /// Reads what is written down about the bytes of a file.
    ///
    /// # Errors
    ///
    /// Fails if the query fails. [`is_unreadable`] says whether it is because nobody can read that any more.
    pub async fn find_blob(&self, named: &NamedBlob) -> Result<(), DbError> {
        let _size: Option<i64> =
            sqlx::query_scalar("SELECT size_bytes FROM blobs WHERE workspace_id = $1 AND id = $2")
                .bind(named.workspace)
                .bind(named.blob)
                .fetch_optional(&self.pool)
                .await?;
        Ok(())
    }

    /// Reads all of it, a piece at a time.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn inspect_blob(&self, kept: &KeptBlob) -> Result<BlobState, DbError> {
        let found = match self.damage_of_blob(kept).await {
            Ok(None) => return Ok(BlobState::Whole),
            Err(error) if is_unreadable(&error) => Ok(BlobDamage::Unreadable),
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

    /// Which files and previews have these bytes, 20 at most. The archive of an import is on no page.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn places_of(&self, blob: &BlobRef) -> Result<Vec<FilePlace>, DbError> {
        let rows: Vec<(Uuid, Uuid)> = sqlx::query_as(
            "SELECT page_id, id FROM files WHERE workspace_id = $1 AND blob_id = $2
             UNION ALL
             SELECT page_id, picture_id FROM link_previews WHERE workspace_id = $1 AND picture_id = $2
              ORDER BY 2, 1 LIMIT $3",
        )
        .bind(blob.workspace.0)
        .bind(blob.id)
        .bind(PLACES)
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.into_iter().map(place).collect())
    }
}
