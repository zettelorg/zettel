//! Opening the index of a workspace, or making an empty one.

use std::path::Path;

use zettel_index::{Broken, Index, Opened, RebuildReason};

use super::copy::Trouble;
use super::place::IndexFolder;

/// Where an index is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lives {
    OnDisk,
    InMemory,
}

/// The index in `folder`, or a new one and why. With `anew` whatever is there goes. If nothing can be written there,
/// it is one in memory.
pub(super) fn open_or_make(
    folder: Option<&IndexFolder>,
    anew: bool,
) -> Result<(Index, Option<RebuildReason>, Lives), Trouble> {
    let Some(folder) = folder else {
        return Ok((Index::in_memory()?, None, Lives::InMemory));
    };
    let reason = if anew {
        RebuildReason::Damaged
    } else {
        match Index::open(&folder.current) {
            Opened::Ready(index) => return Ok((*index, None, Lives::OnDisk)),
            Opened::Rebuild(reason) => reason,
            // It is tried again: nobody knows whether anything is wrong with it.
            Opened::Unavailable(cause) => return Err(Broken::Unavailable(cause).into()),
        }
    };
    match make(&folder.current) {
        Ok(index) => Ok((index, Some(reason), Lives::OnDisk)),
        Err(trouble) => {
            let error = anyhow::Error::from(trouble);
            tracing::error!(
                ?error,
                "a search index cannot be stored, and lives in memory"
            );
            Ok((Index::in_memory()?, Some(reason), Lives::InMemory))
        }
    }
}

/// An empty index in an empty folder.
pub(super) fn make(folder: &Path) -> Result<Index, Trouble> {
    IndexFolder::prepare(folder)?;
    Ok(Index::create(folder)?)
}
