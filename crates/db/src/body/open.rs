//! Reading a body whole.

use zettel_api::UserId;
use zettel_collab::{BodyId, Generation, LogEntry, OpenBody, StoredBody};
use zettel_doc::engine::ClientId;

use super::{BodyRef, DamagedBody, Writer};
use crate::stub::not_built;
use crate::{Db, DbError};

/// What there was when a body was read.
#[derive(Debug, Clone)]
pub enum Opened<T> {
    Body(T),
    /// It cannot be read. That is stored, and it stays so until somebody recovers the page.
    Damaged(DamagedBody),
    /// The page was deleted for good.
    Gone,
}

/// A body as it is stored at one moment, for work in the background and for plain reads.
#[derive(Debug, Clone)]
pub struct ReadBody {
    pub body: BodyId,
    pub content: StoredBody,
    /// The last entry, in the log or in the snapshot.
    pub last: LogEntry,
}

impl Db {
    /// Reads a page for its room, with the notes of unseen text. Makes the row if the page was never
    /// opened.
    ///
    /// Snapshot and log are read in one `REPEATABLE READ` transaction. A snapshot with another hash, a
    /// hole in the log and an unknown schema version are found here and stored as [`Damage`](super::Damage).
    /// Whether the engine can read the bytes, the caller finds out: see [`Db::mark_damaged`].
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or `writer` is not the newest.
    pub async fn open_body(
        &self,
        _writer: &Writer,
        _body: &BodyRef,
    ) -> Result<Opened<OpenBody>, DbError> {
        not_built()
    }

    /// Reads what is stored without writing anything: a page that was never opened is empty, and damage
    /// that nobody has seen before is only reported.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn read_body(&self, _body: &BodyRef) -> Result<Opened<ReadBody>, DbError> {
        not_built()
    }

    /// Whose a client id is. `None` if nothing was ever stored under it.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn client_owner(
        &self,
        _body: &BodyRef,
        _generation: Generation,
        _client: ClientId,
    ) -> Result<Option<UserId>, DbError> {
        not_built()
    }
}
