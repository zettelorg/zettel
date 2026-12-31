//! Which program an archive comes from. The archive says it by itself: each program puts a file into its exports that no
//! other does.

use crate::archive::{Archive, EntryPath, META_FILE};
use zettel_export::EntryPath as ExportPath;

/// A program whose exports this crate reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    /// Read with [`crate::Export`].
    Trilium,
    /// Zettel itself. Read with [`crate::ZettelExport`].
    Zettel,
}

impl Program {
    /// The program that has made an archive, or `None` if it is none of these.
    #[must_use]
    pub fn of<R>(archive: &Archive<R>) -> Option<Self> {
        let has = |name| EntryPath::parse(name).is_ok_and(|path| archive.has_name(&path));
        // In this order: a note in Trilium can be called as the folder that Zettel puts its files in, and no page can be
        // called as the metadata of Trilium.
        if has(META_FILE) {
            Some(Self::Trilium)
        } else if has(ExportPath::MANIFEST) {
            Some(Self::Zettel)
        } else {
            None
        }
    }
}
