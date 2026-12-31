//! Reads the ZIP export of a Trilium instance: HTML format, format version 2.
//!
//! The input is any seekable reader and the output is typed data. Nothing here touches a
//! database, the network or the filesystem, and nothing is async: run it on a blocking thread.
//!
//! 1. [`Export::open`] vets the archive against the caller's [`Limits`] and reads the note tree.
//! 2. [`Export::skip_reason`] says which notes are not imported, and why. Every note of the export is among the notes of
//!    the [`NoteTree`], or among those that it has rejected.
//! 3. [`Export::convert`] turns one note at a time into a [`Document`], a block tree that is independent of any editor,
//!    and says what is lost of it. [`Export::copy_file`] streams the files it refers to.
//!
//! The input is untrusted. Any bytes at all give a result or a typed error: no panic, no
//! unbounded recursion, and no memory use beyond what the limits allow.

mod archive;
mod convert;
mod document;
mod error;
mod export;
mod html;
mod language;
mod limits;
mod links;
mod listed;
mod plan;
mod report;
mod special;
mod text;
mod tree;
mod warning;

pub use archive::{
    Archive, ArchiveError, EntryPath, EntryState, IgnoredEntry, IgnoredReason, PathProblem,
};
pub use convert::ConvertedNote;
pub use document::{
    Block, CalloutTone, CellKind, CodeBlock, Color, Document, EmbeddedImage, ExternalUrl, FileRef,
    FileSource, HeadingLevel, ImageAlign, ImageBlock, ImageSource, ImageWidth, Inline,
    InvalidImage, InvalidUrl, LinkTarget, MAX_NESTING, Mark, Marks, NoteLinkText, Numbering,
    RasterFormat, Table, TableCell, TableRow, TaskState, TextBlock, TextKind, TextRun,
};
pub use error::ImportError;
pub use export::Export;
pub use language::CodeLanguage;
pub use limits::{Limits, RATIO_FLOOR_BYTES};
pub use listed::Listed;
pub use report::{SkipReason, UnresolvedLink, UnresolvedReason};
pub use tree::{
    Attachment, AttachmentId, BodyFormat, ClonePlacement, InvalidId, MetaError, Note, NoteId,
    NoteTree, NoteType, RejectedNote, RejectedProblem,
};
pub use warning::{ContentLoss, Counted, CountedWarning, LossKind, NoteWarning, Warning};
