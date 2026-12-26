//! Storing what people type.

use std::sync::Arc;

use zettel_collab::{Batch, BatchOutcome};

use super::Writer;
use crate::stub::not_built;
use crate::{Db, DbError};

/// Why nothing is known to be stored of any page.
#[derive(Debug, thiserror::Error)]
pub enum SaveError {
    /// Another server has started. This one has to stop.
    #[error("another server writes in this database now")]
    Fenced,
    /// The answer to `COMMIT` is missing. The same batches have to go again, each alone.
    #[error("nobody knows whether this was stored")]
    Unclear(#[source] DbError),
    /// Nothing was stored.
    #[error("nothing was stored")]
    Failed(#[source] DbError),
}

impl Db {
    /// Stores the batches of several pages in one transaction, and says for each how it went, in their
    /// order.
    ///
    /// - A page that somebody else has locked is skipped and not waited for: `Locked`.
    /// - Rows, the owners of new client ids and the notes of unseen text of a page are stored together or
    ///   not at all.
    /// - Rows that are there already, byte for byte and by this server, are from an attempt whose answer was
    ///   lost: `Saved`. The notes then stay as they are, because they may have changed since. Other rows
    ///   under these numbers: `Conflict`, and none of the batch stays.
    /// - A batch without rows only settles notes.
    ///
    /// The outcomes that this gives are `Saved`, `Locked`, `Conflict`, `Gone`, `Replaced` and `Damaged`.
    /// `Failed` and `Unclear` are for the caller to say, from the error.
    ///
    /// # Errors
    ///
    /// See [`SaveError`].
    pub async fn save_bodies(
        &self,
        _writer: &Writer,
        _batches: &[Arc<Batch>],
    ) -> Result<Vec<BatchOutcome>, SaveError> {
        not_built().map_err(SaveError::Failed)
    }
}
