//! Whose an archive is, by the names in it.

use zettel_export::EntryPath as ExportPath;
use zip::read::ZipFileEntry;

use super::META_FILE;
use crate::program::Program;
use crate::vault::is_hidden;

/// What was seen of the names so far.
#[derive(Debug, Default)]
pub(super) struct Packed {
    /// The program whose sign is at the top.
    at_top: Option<Program>,
    /// The one folder that everything is in, with its stroke.
    folder: Option<String>,
    is_split: bool,
    /// The program whose sign is at the top of that folder.
    in_folder: Option<Program>,
}

/// Which program an archive is of. `None`: it is a folder that somebody has packed.
#[derive(Debug, Default)]
pub(super) struct Whose {
    pub(super) program: Option<Program>,
    /// The folder around an export that was unpacked and packed again.
    folder: Option<String>,
}

/// The program that puts a file of this name into its exports, unless there is the sign of another one already: a note in
/// Trilium can be called as the folder that Zettel puts its files in, and no page can be called as the metadata of Trilium.
fn seen(before: Option<Program>, name: &str) -> Option<Program> {
    match name {
        META_FILE => Some(Program::Trilium),
        ExportPath::MANIFEST => before.or(Some(Program::Zettel)),
        _ => before,
    }
}

/// Some programs write `./a` for `a`.
fn plain(name: &str) -> &str {
    name.trim_start_matches("./")
}

impl Packed {
    pub(super) fn see(&mut self, entry: &ZipFileEntry<'_>) {
        let name = String::from_utf8_lossy(entry.name_raw());
        let name = plain(&name);
        self.at_top = seen(self.at_top, name);
        let (folder, inner) = name.split_once('/').unwrap_or((name, ""));
        if self.is_split || is_hidden(folder) {
            return;
        }
        let known = self
            .folder
            .as_deref()
            .map(|known| known.trim_end_matches('/'));
        if !name.contains('/') || known.is_some_and(|known| known != folder) {
            self.is_split = true;
            return;
        }
        if known.is_none() {
            self.folder = Some(format!("{folder}/"));
        }
        self.in_folder = seen(self.in_folder, inner);
    }

    pub(super) fn whose(self) -> Whose {
        let in_folder = self.in_folder.filter(|_| !self.is_split);
        Whose {
            program: self.at_top.or(in_folder),
            folder: self
                .folder
                .filter(|_| self.at_top.is_none() && in_folder.is_some()),
        }
    }
}

impl Whose {
    /// The name of a file without the folder around all of them. `None` for that folder itself, and for what a system has put
    /// beside it.
    pub(super) fn inner<'n>(&self, name: &'n str) -> Option<&'n str> {
        match &self.folder {
            Some(folder) => plain(name)
                .strip_prefix(&**folder)
                .filter(|inner| !inner.is_empty()),
            None => Some(name),
        }
    }
}
