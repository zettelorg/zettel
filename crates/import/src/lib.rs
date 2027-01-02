//! Reads the ZIP exports of other programs, and those of Zettel itself. [`Program::of`] says whose an archive is.
//!
//! The input is any seekable reader and the output is typed data. Nothing here touches a
//! database, the network or the filesystem, and nothing is async: run it on a blocking thread.
//!
//! [`Archive`], which vets the ZIP, and the [`Limits`] are the same for all of them. Then each program has a reader of its
//! own. That of Zettel is [`ZettelExport`]: its pages are blocks already, by the types that wrote them. A folder of Markdown,
//! also one of Obsidian, is a [`Vault`]: it says where each link leads, and `zettel-doc` reads the texts. That of Notion is
//! [`NotionExport`]: as HTML it goes the way of Trilium, and as Markdown that of a folder. All else here is
//! about Trilium, whose exports are HTML, in format version 2:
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
mod foreign;
mod html;
mod language;
mod limits;
mod links;
mod listed;
mod map;
mod notion;
mod plan;
mod program;
mod report;
mod special;
mod text;
mod tree;
mod vault;
mod warning;
mod zettel;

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
pub use foreign::Foreign;
pub use html::notion_css as notion_color;
pub use language::CodeLanguage;
pub use limits::{Limits, RATIO_FLOOR_BYTES};
pub use listed::Listed;
pub use notion::{
    CellValue, Choice, Column, ColumnKind, NotionExport, NotionKind, NotionLead, NotionSheet,
    NotionText, RowSays, Table as NotionTable, TableDamage as NotionTableDamage,
};
pub use program::Program;
pub use report::{SkipReason, UnresolvedLink, UnresolvedReason};
pub use tree::{
    Attachment, AttachmentId, BodyFormat, ClonePlacement, InvalidId, MetaError, Note, NoteId,
    NoteTree, NoteType, RejectedNote, RejectedProblem,
};
pub use vault::{
    Asked, Card, Front, Kind, Leaf, Property, Thing, Value, Vault, VaultFile, Written,
};
pub use warning::{ContentLoss, Counted, CountedWarning, LossKind, NoteWarning, Warning};
pub use zettel_export::{DatabasePieces, PageRoom, ThreadRecord};

pub use zettel::{
    Lack, Missing, Moved, PageFile, Pieces, Sheet, SheetId, ZettelError, ZettelExport,
};
