//! Where the bytes are.

use anyhow::anyhow;
use bytes::Bytes;
use futures_util::Stream;
use futures_util::stream::BoxStream;
use uuid::Uuid;
use zettel_api::WorkspaceId;
use zettel_doc::media::MediaType;

use super::pg_chunks;
use crate::{Db, DbError};

/// How large the pieces are that bytes are stored in, all but the last.
pub const CHUNK_BYTES: usize = 256 * 1024;

/// The SHA-256 of the content of a file. Only to find equal content again: it is not to be sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha256Hash(pub [u8; 32]);

/// Some bytes that belong together, and the store that has them.
#[derive(Debug, Clone)]
pub struct BlobRef {
    pub(super) workspace: WorkspaceId,
    pub(super) id: Uuid,
    pub(super) store: BlobStore,
}

impl BlobRef {
    /// The blob with this key, whose store is of this `kind`.
    pub(crate) fn stored(
        db: &Db,
        (workspace, id): (WorkspaceId, Uuid),
        kind: &str,
    ) -> Result<Self, DbError> {
        Ok(Self {
            workspace,
            id,
            store: BlobStore::of_kind(kind, db)?,
        })
    }

    /// To know it again. No client learns it.
    #[must_use]
    pub fn id(&self) -> Uuid {
        self.id
    }

    #[must_use]
    pub fn store(&self) -> &BlobStore {
        &self.store
    }
}

/// The keys of several blobs, as statements take them: one from each list belong together.
#[derive(Debug, Default)]
pub(super) struct Keys {
    pub(super) workspaces: Vec<Uuid>,
    pub(super) ids: Vec<Uuid>,
}

impl Extend<(Uuid, Uuid)> for Keys {
    fn extend<T: IntoIterator<Item = (Uuid, Uuid)>>(&mut self, keys: T) {
        for (workspace, id) in keys {
            self.workspaces.push(workspace);
            self.ids.push(id);
        }
    }
}

/// What was found out while bytes came in.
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

/// Why bytes could not be stored.
#[derive(Debug, thiserror::Error)]
pub enum PutError<E> {
    /// They stopped coming.
    #[error("the bytes stopped coming")]
    Source(#[source] E),
    #[error(transparent)]
    Store(DbError),
}

/// A place for bytes, as `blob_stores.kind` names it.
#[derive(Debug, Clone)]
pub enum BlobStore {
    /// In `blob_chunks`.
    Postgres(Db),
}

impl BlobStore {
    pub(super) fn of_kind(kind: &str, db: &Db) -> Result<Self, DbError> {
        match kind {
            "postgres" => Ok(Self::Postgres(db.clone())),
            _ => Err(DbError::Internal(anyhow!("{kind:?} is no kind of store"))),
        }
    }

    /// Stores all that `pieces` gives, and waits for one while it stores the one before. Every piece but the
    /// last has [`CHUNK_BYTES`].
    ///
    /// # Errors
    ///
    /// Leaves what is stored already: see [`Incoming`](super::Incoming).
    pub async fn put<E>(
        &self,
        blob: &BlobRef,
        pieces: impl Stream<Item = Result<Bytes, E>> + Send,
    ) -> Result<(), PutError<E>> {
        match self {
            // On the heap: it has room for a statement and for a piece that comes at the same time, and whoever waits for this
            // has room for all of it once more.
            Self::Postgres(db) => Box::pin(pg_chunks::put(db, blob, pieces)).await,
        }
    }

    /// The bytes in `range`, one query for each chunk, and the next one ahead of the reader. An error ends it.
    ///
    /// No connection waits for the reader: each query is done in a task of its own, and ends whether or not
    /// anybody asks for more.
    pub fn read(
        &self,
        blob: &BlobRef,
        range: ByteRange,
    ) -> BoxStream<'static, Result<Bytes, DbError>> {
        match self {
            Self::Postgres(db) => Box::pin(pg_chunks::read(db, blob, range)),
        }
    }

    /// Deletes a part of the bytes of these blobs, which are gone and on the list of those (`dropped_blobs`), and
    /// takes the blobs off that list of which it sees no byte any more. Returns how many blobs that were.
    ///
    /// Only the store can say that nothing of a blob is left, and it says so by what it sees, never by how much it
    /// has just deleted. It can be stopped at any time, done again, and done by several at once.
    pub(super) async fn delete_part(&self, blobs: &Keys) -> Result<u64, DbError> {
        match self {
            Self::Postgres(db) => pg_chunks::delete_part(db, blobs).await,
        }
    }
}
