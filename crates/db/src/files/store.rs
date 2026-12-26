//! Where the bytes are.

use anyhow::anyhow;
use bytes::Bytes;
use futures_util::stream::{self, BoxStream};
use uuid::Uuid;
use zettel_api::WorkspaceId;
use zettel_doc::media::MediaType;

use crate::Db;

/// Bytes on their way in, in pieces of any size, or why they stop.
pub type ByteStream<'a> = BoxStream<'a, anyhow::Result<Bytes>>;

/// The SHA-256 of the content of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha256Hash(pub [u8; 32]);

/// Some bytes that belong together, and the store that has them.
#[derive(Debug, Clone)]
pub struct BlobRef {
    workspace: WorkspaceId,
    id: Uuid,
    store: BlobStore,
}

impl BlobRef {
    #[must_use]
    pub fn workspace_id(&self) -> WorkspaceId {
        self.workspace
    }

    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    #[must_use]
    pub fn store(&self) -> &BlobStore {
        &self.store
    }
}

/// What was found out while bytes were stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stored {
    pub size: u64,
    pub sha256: Sha256Hash,
    /// By the bytes themselves, whatever the client says.
    pub media: MediaType,
}

/// From `start` up to, and without, `end`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ByteRange {
    pub start: u64,
    pub end: u64,
}

/// Why bytes could not be stored or read.
#[derive(Debug, thiserror::Error)]
pub enum BlobError {
    /// Whoever sends them stopped, or sent too many.
    #[error("the bytes stopped coming")]
    Source(#[source] anyhow::Error),
    #[error("the store failed")]
    Store(#[source] anyhow::Error),
}

/// A place for bytes, as `blob_stores.kind` names it.
#[derive(Debug, Clone)]
pub enum BlobStore {
    /// In `blob_chunks`, in pieces of 256 KiB.
    Postgres(Db),
}

impl BlobStore {
    /// Stores all that `bytes` gives, one statement for each chunk.
    ///
    /// # Errors
    ///
    /// Leaves what is stored already: whoever began the upload cleans up.
    pub async fn put(&self, _blob: &BlobRef, _bytes: ByteStream<'_>) -> Result<Stored, BlobError> {
        Err(not_built())
    }

    /// The bytes in `range`, one query for each chunk, and the next one ahead of the reader.
    pub fn read<'a>(
        &'a self,
        _blob: &'a BlobRef,
        _range: ByteRange,
    ) -> BoxStream<'a, Result<Bytes, BlobError>> {
        Box::pin(stream::once(async { Err(not_built()) }))
    }

    /// Deletes the bytes, if there are any.
    ///
    /// # Errors
    ///
    /// Fails if the store does.
    pub async fn delete(&self, _blob: &BlobRef) -> Result<(), BlobError> {
        Err(not_built())
    }
}

fn not_built() -> BlobError {
    BlobError::Store(anyhow!("this is not built yet"))
}
