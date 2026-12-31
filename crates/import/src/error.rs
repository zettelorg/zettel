//! The crate's top-level error.

use crate::archive::ArchiveError;
use crate::report::SkipReason;
use crate::tree::{MetaError, NoteId};
use crate::zettel::ZettelError;

/// Why an export, or one of its notes, could not be read.
#[derive(Debug, thiserror::Error)]
pub enum ImportError {
    /// The archive is unsafe, over a limit, or unreadable.
    #[error(transparent)]
    Archive(#[from] ArchiveError),
    /// No program that this crate knows has made the archive: see [`crate::Program`].
    #[error("the archive is no export of Trilium or Zettel, and has no notes in Markdown")]
    NotAnExport,
    /// It is an export of Zettel, and not one that can be read.
    #[error(transparent)]
    Zettel(#[from] ZettelError),
    /// The archive has no `!!!meta.json`, so it is not a Trilium export.
    #[error("the archive has no `!!!meta.json`; it is not a Trilium export")]
    MissingMeta,
    /// The metadata cannot be understood.
    #[error(transparent)]
    Meta(#[from] MetaError),
    /// There is less memory for this than it takes: see [`crate::Export::convert_within`].
    #[error("it takes at least {needs} bytes of memory")]
    NoRoom {
        /// Try again with this much. That may be too little as well.
        needs: usize,
    },
    /// The export has no note with this id.
    #[error("the export has no note `{id}`")]
    UnknownNote {
        /// The id asked for.
        id: NoteId,
    },
    /// The note is one that [`crate::Export::skip_reason`] has a reason for.
    #[error("note `{id}` cannot be imported: {reason}")]
    NotImportable {
        /// The note.
        id: NoteId,
        /// Why.
        reason: SkipReason,
    },
}
