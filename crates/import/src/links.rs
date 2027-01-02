//! Working out what a link or image address in a note refers to.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use percent_encoding::percent_decode_str;

use crate::archive::{EntryDir, EntryPath};
use crate::document::{ExternalUrl, FileRef, FileSource};
use crate::text::{cut, shorten};
use crate::tree::{AttachmentId, Note, NoteId, NoteIndex, NoteTree, PathTarget};

/// Everything needed to resolve the addresses in one note.
pub(crate) struct Links<'a> {
    tree: &'a NoteTree,
    /// How large an entry of the archive is, if that has it.
    size_of: &'a dyn Fn(&EntryPath) -> Option<u64>,
    /// Whether the note at an index of the tree is imported.
    is_imported: &'a dyn Fn(NoteIndex) -> bool,
    /// Notes that another export has.
    elsewhere: &'a HashSet<NoteId>,
    /// The directory of the note's own file, which relative addresses start from.
    directory: EntryDir,
    /// The files referred to so far. Every further reference shares the first one.
    files: RefCell<HashMap<PathTarget, Arc<FileRef>>>,
}

/// What an address refers to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Address<'a> {
    Note {
        note: &'a Note,
        anchor: Anchor,
    },
    /// A note in the export that is not imported.
    SkippedNote(&'a Note),
    /// A note in another export: see [`crate::Export::know`].
    Elsewhere {
        note: NoteId,
        anchor: Anchor,
    },
    File(Arc<FileRef>),
    External(ExternalUrl),
    /// The same note.
    SamePage(Anchor),
    /// An attachment whose content the archive does not have.
    MissingAttachment,
    /// Something of Trilium's that the export does not contain.
    Unknown,
    /// Not safe to follow, or not an address.
    Unsafe,
}

/// Whether an address points at a place inside its target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Anchor {
    WholeNote,
    Inside,
}

impl<'a> Links<'a> {
    pub(crate) fn new(
        tree: &'a NoteTree,
        note: &Note,
        size_of: &'a dyn Fn(&EntryPath) -> Option<u64>,
        is_imported: &'a dyn Fn(NoteIndex) -> bool,
        elsewhere: &'a HashSet<NoteId>,
    ) -> Self {
        let directory = note.data_file.as_ref().map(EntryPath::directory);
        Self {
            tree,
            size_of,
            is_imported,
            elsewhere,
            directory: directory.unwrap_or_default(),
            files: RefCell::default(),
        }
    }

    pub(crate) fn resolve(&self, address: &str) -> Address<'a> {
        let address = address.trim();
        // Web pages write a button so that a script answers, and it leads to where its reader is already.
        if matches!(address, "" | "#" | "#/") {
            return Address::SamePage(Anchor::WholeNote);
        }
        if let Some(fragment) = address.strip_prefix('#') {
            return self.in_app(fragment);
        }
        if address.starts_with("//") {
            return external(&format!("https:{address}"));
        }
        // The exporter encodes the names in links, but not those in image addresses.
        if let Some(found) = self.in_archive(address, Anchor::WholeNote) {
            return found;
        }
        if has_scheme(address) {
            return external(address);
        }
        let (path, fragment) = address.split_once('#').unwrap_or((address, ""));
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let Ok(path) = percent_decode_str(path).decode_utf8() else {
            return Address::Unknown;
        };
        self.in_archive(&path, anchor(query, fragment))
            .or_else(|| self.server_path(&path))
            .unwrap_or(Address::Unknown)
    }

    /// How large a file of the archive is.
    pub(crate) fn size_of(&self, entry: &EntryPath) -> Option<u64> {
        (self.size_of)(entry)
    }

    /// A note by its id alone.
    pub(crate) fn note(&self, id: &NoteId) -> Address<'a> {
        self.tree.index(id).map_or(Address::Unknown, |index| {
            self.note_at(index, Anchor::WholeNote)
        })
    }

    /// The content of a file or image note.
    pub(crate) fn note_file(&self, note: &Note) -> Option<Arc<FileRef>> {
        let index = self.tree.index(&note.id)?;
        self.file(PathTarget::Note(index), || {
            let told = note.oddities.as_ref();
            let told = told.and_then(|odd| odd.file_name.as_deref());
            let name = told.unwrap_or(&note.title);
            Some(FileRef {
                entry: note.data_file.clone()?,
                source: FileSource::Note(note.id.clone()),
                name: cut(name, MAX_NAME_CHARS).unwrap_or(name).to_owned(),
                mime: note.mime.to_string(),
            })
        })
    }

    fn note_at(&self, index: NoteIndex, anchor: Anchor) -> Address<'a> {
        match self.tree.note_at(index) {
            Some(note) if (self.is_imported)(index) => Address::Note { note, anchor },
            Some(note) => Address::SkippedNote(note),
            None => Address::Unknown,
        }
    }

    /// Trilium's in-app form: `root/parentId/noteId?viewMode=…&attachmentId=…`, or an anchor in
    /// the same note.
    fn in_app(&self, fragment: &str) -> Address<'a> {
        let (path, query) = fragment.split_once('?').unwrap_or((fragment, ""));
        let last = path.rsplit('/').next().unwrap_or(path);
        let attachment = query
            .split('&')
            .find_map(|pair| pair.strip_prefix("attachmentId="));
        if let Some(id) = attachment {
            return self.attachment(id);
        }
        let note = NoteId::parse(last).ok();
        let anchor = anchor(query, "");
        if let Some(index) = note.as_ref().and_then(|note| self.tree.index(note)) {
            return self.note_at(index, anchor);
        }
        match note.filter(|note| self.elsewhere.contains(note)) {
            Some(note) => Address::Elsewhere { note, anchor },
            None if path.contains('/') || path == "root" => Address::Unknown,
            None => Address::SamePage(Anchor::Inside),
        }
    }

    /// A path relative to the note's file.
    fn in_archive(&self, path: &str, anchor: Anchor) -> Option<Address<'a>> {
        let path = self.directory.follow(path)?;
        match self.tree.at_path(&path)? {
            PathTarget::Note(index) => Some(self.note_at(index, anchor)),
            target @ PathTarget::Attachment(_) => Some(self.attachment_file(target)),
        }
    }

    /// A path on the Trilium server, which stays in a note when the exporter could not rewrite
    /// it: `api/attachments/{id}/…`, `api/images/{noteId}/…`, `api/notes/{noteId}/…`.
    fn server_path(&self, path: &str) -> Option<Address<'a>> {
        let mut parts = path
            .split('/')
            .skip_while(|part| matches!(*part, "" | "." | ".."));
        if parts.next() != Some("api") {
            return None;
        }
        let (kind, id) = (parts.next()?, parts.next()?);
        match kind {
            "attachments" => Some(self.attachment(id)),
            "images" | "notes" => Some(self.note(&NoteId::parse(id).ok()?)),
            _ => None,
        }
    }

    fn attachment(&self, id: &str) -> Address<'a> {
        AttachmentId::parse(id)
            .ok()
            .and_then(|id| self.tree.attachment(&id))
            .map_or(Address::MissingAttachment, |target| {
                self.attachment_file(target)
            })
    }

    fn attachment_file(&self, target: PathTarget) -> Address<'a> {
        let PathTarget::Attachment(attachment) = target else {
            return Address::Unknown;
        };
        let file = self.file(target, || {
            let (owner, attachment) = self.tree.attachment_at(attachment)?;
            Some(FileRef {
                entry: attachment.data_file.clone()?,
                source: FileSource::Attachment {
                    id: attachment.id.clone(),
                    owner: owner.id.clone(),
                },
                name: attachment.title.to_string(),
                mime: attachment.mime.to_string(),
            })
        });
        file.map_or(Address::MissingAttachment, Address::File)
    }

    /// The shared reference to a file, if the archive has it.
    fn file(
        &self,
        target: PathTarget,
        make: impl FnOnce() -> Option<FileRef>,
    ) -> Option<Arc<FileRef>> {
        if let Some(file) = self.files.borrow().get(&target) {
            return Some(Arc::clone(file));
        }
        let file = Arc::new(make().filter(|file| self.size_of(&file.entry).is_some())?);
        self.files.borrow_mut().insert(target, Arc::clone(&file));
        Some(file)
    }
}

/// Longest file name taken from a label, in characters.
const MAX_NAME_CHARS: usize = 1000;

/// Trilium writes a link into a page as `?bookmark=…`; a plain fragment means the same.
fn anchor(query: &str, fragment: &str) -> Anchor {
    let has_bookmark = query.split('&').any(|pair| pair.starts_with("bookmark="));
    match has_bookmark || !fragment.is_empty() {
        true => Anchor::Inside,
        false => Anchor::WholeNote,
    }
}

/// Whether the address holds its content itself.
pub(crate) fn is_data(address: &str) -> bool {
    address
        .trim_start()
        .get(.."data:".len())
        .is_some_and(|start| start.eq_ignore_ascii_case("data:"))
}

/// What a `data:` address says about its content: everything before the content itself.
pub(crate) fn data_header(address: &str) -> String {
    let header = address.trim_start().split(',').next().unwrap_or_default();
    shorten(header)
}

fn external(address: &str) -> Address<'static> {
    ExternalUrl::parse(address).map_or(Address::Unsafe, Address::External)
}

/// Whether the address starts with a scheme. Control characters are skipped, as browsers do.
fn has_scheme(address: &str) -> bool {
    let start: String = address
        .chars()
        .filter(|c| !c.is_control())
        .take_while(|c| !matches!(c, '/' | '?' | '#'))
        .take(64)
        .collect();
    start.split_once(':').is_some_and(|(scheme, _)| {
        scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}
