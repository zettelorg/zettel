//! The note tree described by `!!!meta.json`.

mod attribute;
mod build;
mod details;
mod draft;
mod id;
mod index;
mod json;
mod made;
mod note_type;
mod raw;
mod relations;
mod stream;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::ops::Range;
use std::sync::Arc;

use crate::archive::EntryPath;
use crate::limits::Limits;
use crate::listed::Listed;
use crate::warning::{ContentLoss, NoteWarning};

pub use id::{AttachmentId, InvalidId, NoteId};
pub(crate) use index::{AttachmentIndex, NoteIndex};
pub(crate) use made::{MadeNote, PER_FILE, PER_NOTE};
pub use note_type::NoteType;
pub(crate) use relations::{Relations, short_name};
pub(crate) use stream::Broken;

/// Why `!!!meta.json` could not be understood as an export.
#[derive(Debug, thiserror::Error)]
pub enum MetaError {
    /// It is not JSON.
    #[error("`!!!meta.json` is not valid JSON: {detail}")]
    InvalidJson {
        /// The JSON parser's message.
        detail: String,
    },
    /// What it says about a note is nested deeper than anything that Trilium writes.
    #[error("a note in `!!!meta.json` has values nested more than {limit} levels deep")]
    TooDeep {
        /// The cap.
        limit: usize,
    },
    /// It has more notes than [`Limits::max_notes`].
    #[error("the export has more than {limit} notes")]
    TooManyNotes {
        /// The cap.
        limit: usize,
    },
    /// The notes together have an unreasonable number of attributes and attachments, or
    /// unreasonably long texts and paths: see [`Limits::max_held_bytes`].
    #[error("the notes have too many attributes, attachments or path characters")]
    TooManyDetails,
    /// It is JSON, but has no `files` list.
    #[error("`!!!meta.json` does not describe a Trilium export")]
    NotAnExport,
    /// The format version is one this crate does not read.
    #[error("the export uses format version {found}; only version 2 is supported")]
    UnsupportedVersion {
        /// The version as written, or `none`.
        found: String,
    },
}

/// Every note in the export, with its place in the tree.
///
/// The lists are in the order the export shows them, parents before children and siblings in
/// their display order.
#[derive(Debug)]
pub struct NoteTree {
    app_version: Option<String>,
    notes: Vec<Note>,
    clones: Vec<ClonePlacement>,
    rejected: Vec<RejectedNote>,
    warnings: Listed<NoteWarning>,
    census: usize,
    held_bytes: usize,
    note_index: HashMap<NoteId, NoteIndex>,
    path_index: HashMap<EntryPath, PathTarget>,
    attachment_index: HashMap<AttachmentId, AttachmentIndex>,
}

/// One note, at the place where the export holds its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    /// The note's id in Trilium.
    pub id: NoteId,
    /// The note above it, whatever its type; `None` at the top of the export.
    pub parent: Option<NoteId>,
    /// The title as typed, but cut to [`Limits::max_title_chars`] and without control characters.
    /// There is a warning if that changed it.
    pub title: Box<str>,
    /// The text Trilium shows before the title at this place in the tree.
    pub prefix: Option<Box<str>>,
    /// The note's type.
    pub note_type: NoteType,
    /// The content's MIME type; empty if the export names none.
    pub mime: Arc<str>,
    /// How a text note's content was written.
    pub format: BodyFormat,
    /// Its labels without a value that mean nothing to Trilium itself, in order: they can become tags.
    pub labels: Box<[Arc<str>]>,
    /// How many further attributes it owns: relations, labels with a value, and what Trilium acts on itself.
    pub other_attributes: u32,
    /// Whether a label makes it a program for Trilium.
    pub(crate) is_script: bool,
    /// Its attachments, in order.
    pub attachments: Box<[Attachment]>,
    /// Where its content should be. `None` for a note exported as a folder only, and for a
    /// protected note.
    pub data_file: Option<EntryPath>,
    /// What only few notes have.
    pub(crate) oddities: Option<Box<Oddities>>,
    /// Which entry of the metadata it is.
    pub(crate) entry: u32,
    /// How long that is, without its children: see [`crate::Export::raw_notes`].
    pub raw_bytes: u32,
}

/// What only few notes have, apart from the rest so that the others take less memory.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Oddities {
    /// What the label `viewType` says.
    pub(crate) view: Option<Box<str>>,
    /// What the label `originalFileName` says.
    pub(crate) file_name: Option<Box<str>>,
    /// What the label `searchString` of a saved search says.
    pub(crate) query: Option<Box<str>>,
    /// What the label `webViewSrc` of a web view says.
    pub(crate) address: Option<Box<str>>,
    /// What the labels `displayRelations` and `hideRelations` of a relation map say: names with commas between them.
    pub(crate) shown_relations: Option<Box<str>>,
    pub(crate) hidden_relations: Option<Box<str>>,
    /// The note that the relation `renderNote` leads to.
    pub(crate) renders: Option<Box<str>>,
    /// What the metadata itself says is lost of this note.
    pub(crate) losses: Vec<ContentLoss>,
    /// The name of its file, if that cannot be used as one.
    pub(crate) unusable_file: Option<Box<str>>,
}

/// The markup of an exported text note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BodyFormat {
    /// HTML, also assumed when the export names no format.
    Html,
    /// Anything else, as written: usually `markdown`.
    Other(String),
}

/// A file stored with a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attachment {
    /// The attachment's id in Trilium.
    pub id: AttachmentId,
    /// Its title, usually the original file name.
    pub title: Arc<str>,
    /// What Trilium uses it for, such as `image` or `file`.
    pub role: Arc<str>,
    /// Its MIME type; empty if the export names none.
    pub mime: Arc<str>,
    /// Where its content should be.
    pub data_file: Option<EntryPath>,
}

/// A second or later place where a note appears in the tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClonePlacement {
    /// The note that appears here again.
    pub note: NoteId,
    /// The note above this placement.
    pub parent: Option<NoteId>,
    /// The text shown before the title at this place.
    pub prefix: Option<Box<str>>,
}

/// An entry of the tree that cannot be addressed as a note.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RejectedNote {
    /// The id as written; empty if there is none.
    pub id: String,
    /// The title, if there is one.
    pub title: Box<str>,
    /// The type it claims.
    pub note_type: NoteType,
    /// The note above it.
    pub parent: Option<NoteId>,
    /// What is wrong with it.
    pub problem: RejectedProblem,
}

/// Why an entry cannot be addressed as a note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RejectedProblem {
    /// The id is missing or malformed.
    InvalidId,
    /// Another note already has this id, and this entry is not marked as a clone of it.
    DuplicateId,
    /// It is a clone of a note that the export does not contain.
    CloneWithoutOriginal,
    /// Its file is the content of another note. In a genuine export every note has its own.
    SharedFile,
}

/// What a path in the archive stands for. Clones resolve to the note they repeat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum PathTarget {
    Note(NoteIndex),
    Attachment(AttachmentIndex),
}

impl NoteTree {
    /// Parses the content of `!!!meta.json`.
    ///
    /// Unknown fields and note types are kept, not refused. A malformed note ends up in
    /// [`NoteTree::rejected`], and a malformed attribute or attachment becomes a warning.
    ///
    /// # Errors
    /// A [`MetaError`] if the file as a whole is not a version 2 export, or is over a limit.
    pub fn parse(mut json: &[u8], limits: &Limits) -> Result<Self, MetaError> {
        Self::read(&mut json, limits, &|_path| None).map_err(|error| match error {
            Broken::Meta(error) => error,
            // A text in memory can be read.
            Broken::Read(error) => MetaError::InvalidJson {
                detail: error.to_string(),
            },
        })
    }

    /// Like [`NoteTree::parse`], from a stream. `share` gives the path itself for one that somebody has already.
    pub(crate) fn read(
        from: &mut dyn Read,
        limits: &Limits,
        share: &dyn Fn(&EntryPath) -> Option<EntryPath>,
    ) -> Result<Self, Broken> {
        build::read(from, limits, share)
    }

    /// The metadata of some notes, by their places, as it is in the stream: see [`crate::Export::raw_notes`].
    pub(crate) fn raw(
        &self,
        from: &mut dyn Read,
        places: Range<usize>,
    ) -> Result<Vec<String>, Broken> {
        raw::read(from, self.notes.get(places).unwrap_or_default())
    }

    /// What these notes are to each other, from a second look at the metadata.
    pub(crate) fn relations(
        &self,
        from: &mut dyn Read,
        notes: &HashSet<NoteIndex>,
    ) -> Result<Relations, Broken> {
        relations::read(from, self, notes)
    }

    /// The Trilium version that wrote the export, if it says.
    #[must_use]
    pub fn app_version(&self) -> Option<&str> {
        self.app_version.as_deref()
    }

    /// Every distinct note.
    #[must_use]
    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    /// The further placements of cloned notes.
    #[must_use]
    pub fn clones(&self) -> &[ClonePlacement] {
        &self.clones
    }

    /// Entries that could not be read as notes. They still count as notes in the export.
    #[must_use]
    pub fn rejected(&self) -> &[RejectedNote] {
        &self.rejected
    }

    /// Problems found while reading the metadata.
    #[must_use]
    pub fn warnings(&self) -> &Listed<NoteWarning> {
        &self.warnings
    }

    /// Notes in the export, each counted once however often it is cloned. This is counted in the
    /// metadata itself, not from the lists here, so that it can show whether they are complete.
    #[must_use]
    pub fn note_count(&self) -> usize {
        self.census
    }

    /// How much memory this takes, about.
    pub(crate) fn held_bytes(&self) -> usize {
        self.held_bytes
    }

    /// Whose content a file of the archive is, if it is an attachment's.
    #[must_use]
    pub fn attachment_in(&self, file: &EntryPath) -> Option<&Attachment> {
        match self.at_path(file)? {
            PathTarget::Attachment(attachment) => self.attachment_at(attachment).map(|(_, it)| it),
            PathTarget::Note(_) => None,
        }
    }

    /// The note with this id.
    #[must_use]
    pub fn note(&self, id: &NoteId) -> Option<&Note> {
        self.index(id).and_then(|index| self.note_at(index))
    }

    /// The place of a note in [`NoteTree::notes`].
    #[must_use]
    pub fn place(&self, id: &NoteId) -> Option<usize> {
        self.index(id).map(NoteIndex::get)
    }

    /// What the export stores, or links to, under this path.
    pub(crate) fn at_path(&self, path: &EntryPath) -> Option<PathTarget> {
        self.path_index.get(path).copied()
    }

    pub(crate) fn index(&self, id: &NoteId) -> Option<NoteIndex> {
        self.note_index.get(id).copied()
    }

    pub(crate) fn note_at(&self, index: NoteIndex) -> Option<&Note> {
        index.of(&self.notes)
    }

    /// The attachment with this id.
    pub(crate) fn attachment(&self, id: &AttachmentId) -> Option<PathTarget> {
        self.attachment_index
            .get(id)
            .copied()
            .map(PathTarget::Attachment)
    }

    pub(crate) fn attachment_at(&self, index: AttachmentIndex) -> Option<(&Note, &Attachment)> {
        let note = self.note_at(index.note())?;
        Some((note, note.attachments.get(index.position())?))
    }
}
