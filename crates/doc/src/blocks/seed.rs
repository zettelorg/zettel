//! The first content of a new page.

use zettel_api::Block;

use super::write::{WriteError, write};
use crate::engine::{
    ClientId, DocEngine, Edit, EditError, Fault, OctoEngine, Snapshot, SnapshotError,
};
use crate::schema::engine_config;

/// Why a page could not be made.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SeedError {
    #[error(transparent)]
    Write(#[from] WriteError),
    /// Mostly because the blocks are too much for one document.
    #[error(transparent)]
    Edit(#[from] EditError),
    #[error(transparent)]
    Snapshot(#[from] SnapshotError),
    #[error(transparent)]
    Fault(#[from] Fault),
}

/// The snapshot of a new page with these blocks. They are written as [`write()`] does.
///
/// # Errors
///
/// When a block can only be read, or the page would be too large.
pub fn seed(blocks: &[Block]) -> Result<Snapshot, SeedError> {
    let nodes = write(blocks)?;
    let mut page = OctoEngine::create(ClientId::random(), engine_config())?;
    page.edit(page.revision(), &Edit::ReplaceAll { nodes })?;
    Ok(page.encode_snapshot()?)
}
