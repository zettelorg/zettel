//! The neutral block tree a note's content is converted to.
//!
//! It is independent of any editor. Every block that holds text has the same shape, one line
//! followed by nested blocks, and differs only in its [`TextKind`].

mod color;
mod embedded;
mod flatten;
mod link;
mod marks;
mod text;

use std::sync::Arc;

pub use color::Color;
pub(crate) use embedded::is_base64_digit;
pub use embedded::{EmbeddedImage, InvalidImage, RasterFormat};
pub use flatten::MAX_NESTING;
pub(crate) use flatten::flatten;
pub use link::{ExternalUrl, FileRef, FileSource, InvalidUrl, LinkTarget, NoteLinkText};
pub use marks::{Mark, Marks};

use crate::language::CodeLanguage;
use crate::tree::NoteId;

/// The content of one note.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Document {
    /// The top-level blocks, in order.
    pub blocks: Vec<Block>,
}

/// One block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Block {
    /// A line of text with blocks nested under it.
    Text(TextBlock),
    /// Source code.
    Code(CodeBlock),
    /// A horizontal rule.
    Divider,
    /// A table.
    Table(Table),
    /// An image.
    Image(ImageBlock),
    /// A file to download.
    File(Arc<FileRef>),
    /// The rows of a database of the same export, where the page shows them.
    Database {
        /// The page of the database.
        note: NoteId,
        /// What it is called.
        title: String,
    },
}

/// A line of text with blocks nested under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextBlock {
    /// What the block is.
    pub kind: TextKind,
    /// Its own text.
    pub line: Vec<Inline>,
    /// The blocks nested under it.
    pub children: Vec<Block>,
}

/// What a [`TextBlock`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextKind {
    /// Plain text.
    Paragraph,
    /// A heading.
    Heading(HeadingLevel),
    /// An item of a bulleted list.
    Bulleted,
    /// An item of a numbered list.
    Numbered(Numbering),
    /// An item of a to-do list.
    ToDo(TaskState),
    /// A collapsible section: the line is its title, the children its body.
    Toggle,
    /// A quotation.
    Quote,
    /// A highlighted note.
    Callout(CalloutTone),
    /// The same with looks of its own.
    Notice {
        /// A sign before its text.
        icon: Option<String>,
        /// What is behind its text.
        color: Option<Color>,
    },
}

/// A heading's level, from 1 (the largest) to 6. Trilium offers 2 to 6.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum HeadingLevel {
    /// `h1`
    One,
    /// `h2`
    Two,
    /// `h3`
    Three,
    /// `h4`
    Four,
    /// `h5`
    Five,
    /// `h6`
    Six,
}

/// How a numbered item gets its number.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Numbering {
    /// The first item of a list, which starts at this number.
    StartAt(i32),
    /// One more than the item before it.
    Continue,
}

/// The state of a to-do item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskState {
    /// Not done.
    Open,
    /// Done.
    Done,
    /// Another of Trilium's states, such as "doing", by the name the markup uses.
    Custom(String),
}

/// The tone of a callout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CalloutTone {
    /// Neutral information.
    Note,
    /// Advice.
    Tip,
    /// Something not to miss.
    Important,
    /// Something to be careful about.
    Warning,
    /// Something dangerous.
    Caution,
}

/// A piece of a line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    /// Text with uniform formatting.
    Text(TextRun),
    /// A line break within the block.
    HardBreak,
}

/// Text with uniform formatting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextRun {
    /// The text; never empty.
    pub text: String,
    /// Its formatting.
    pub marks: Marks,
    /// Where it links to. All the text of one link shares the target.
    pub link: Option<Arc<LinkTarget>>,
}

/// Source code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeBlock {
    /// The language; `None` for plain text or if it is unknown.
    pub language: Option<CodeLanguage>,
    /// The code, verbatim.
    pub text: String,
}

/// A table.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The caption; empty if there is none.
    pub caption: Vec<Inline>,
    /// The rows. They may differ in length, because of merged cells or because the source did.
    pub rows: Vec<TableRow>,
}

/// A table row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableRow {
    /// The cells that start in this row.
    pub cells: Vec<TableCell>,
}

/// A table cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableCell {
    /// Header or data.
    pub kind: CellKind,
    /// Columns the cell covers, at least 1.
    pub columns: u16,
    /// Rows the cell covers, at least 1.
    pub rows: u16,
    /// The content.
    pub blocks: Vec<Block>,
}

/// Whether a cell labels others.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CellKind {
    /// A row or column heading.
    Header,
    /// An ordinary cell.
    Data,
}

/// An image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageBlock {
    /// Where the image comes from.
    pub source: ImageSource,
    /// The alternative text; empty if there is none.
    pub alt: String,
    /// The caption; empty if there is none.
    pub caption: Vec<Inline>,
    /// The display width, if the image was resized.
    pub width: Option<ImageWidth>,
    /// Where it stands, if somebody chose a side for it.
    pub align: Option<ImageAlign>,
    /// Where a click on the image leads.
    pub link: Option<Arc<LinkTarget>>,
}

/// Where an image comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImageSource {
    /// A file in the archive.
    Archive(Arc<FileRef>),
    /// An address on the web. Fetching it reveals the reader to its server.
    Remote(ExternalUrl),
    /// A picture written into the note itself.
    Embedded(EmbeddedImage),
}

/// Where on its line an image stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageAlign {
    Left,
    Center,
    Right,
}

/// The display width of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageWidth {
    /// Percent of the text width, 1 to 100.
    Percent(u8),
    /// CSS pixels.
    Pixels(u16),
}
