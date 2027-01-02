//! Which program an archive comes from. The archive says it by itself: each program puts a file into its exports that no
//! other does, and Notion an id into the names of its files. One without any is a folder of notes, if it has a note. An export that somebody has unpacked and packed again
//! with the folder around it is the same export: [`Archive::open`] reads it without that folder.

use crate::archive::{Archive, EntryPath, META_FILE};
use crate::vault::is_note;
use zettel_export::EntryPath as ExportPath;

/// A program whose exports this crate reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Program {
    /// Read with [`crate::Export`].
    Trilium,
    /// Zettel itself. Read with [`crate::ZettelExport`].
    Zettel,
    /// Read with [`crate::NotionExport`].
    Notion,
    /// None that has made an archive for others: a folder with notes in Markdown, which can be a vault of Obsidian. Read with
    /// [`crate::Vault`].
    Notes,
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
        } else if crate::notion::is_export(archive.paths().map(EntryPath::as_str)) {
            Some(Self::Notion)
        } else if archive.paths().any(|path| is_note(path.as_str())) {
            Some(Self::Notes)
        } else {
            None
        }
    }
}
