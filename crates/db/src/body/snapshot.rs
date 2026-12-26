//! Making the log shorter.

use zettel_collab::{Generation, LogEntry, LogSeq};
use zettel_doc::engine::Snapshot;

use super::{BodyRef, Writer};
use crate::stub::not_built;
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
        _writer: &Writer,
        _body: &BodyRef,
        _new: &NewSnapshot,
    ) -> Result<bool, DbError> {
        not_built()
    }
}
