//! What a page is made of: a flat list of blocks, one to one with the document that browsers edit.
//!
//! The children of a block are the blocks right after it with a larger `indent`. `zettel-doc` maps
//! blocks to the document and back, and to Markdown.

use serde::{Deserialize, Serialize};
use ts_rs::TS;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::body::left_out;
use crate::newtypes::branded;
use crate::text::wire_text;
use crate::words::words;
use crate::{FileId, Icon, LinkHref, PageId, ThreadId, UserId, ViewId};

wire_text! {
    /// The identity of a block, or of a mention, within its page. The editor makes ids too, so they
    /// are not UUIDs.
    #[derive(Debug, PartialOrd, Ord)]
    BlockId {
        what: "block id",
        rule: "ASCII letters, digits, dots, hyphens and underscores",
        format: "block-id",
        chars: 1..=200,
        normalize: |raw| raw,
        accept: is_id,
        read: as_str,
        typescript: (as = "<Self as crate::newtypes::Branded>::Brand"),
    }
}

wire_text! {
    /// The language of a code block, such as `rust` or `c++`, in lower case.
    #[derive(Debug)]
    CodeLanguage {
        what: "code language",
        rule: "ASCII letters, digits and the characters + # . -",
        format: "code-language",
        chars: 1..=40,
        normalize: |raw| raw.to_ascii_lowercase(),
        accept: |text| text.bytes().all(|b| b.is_ascii_alphanumeric() || b"+#.-".contains(&b)),
        read: as_str,
        typescript: (type = "string"),
    }
}

branded!(BlockId);

/// The characters that the id of a block or a mention is made of. Browsers keep what they
/// know of a block under its id, so they read ids by this rule too: the UI gets it with [`crate::WIRE_LIMITS`].
pub const ID_ALPHABET: &str = "-.0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ_abcdefghijklmnopqrstuvwxyz";

fn is_id(text: &str) -> bool {
    text.bytes().all(|b| ID_ALPHABET.as_bytes().contains(&b))
}

impl BlockId {
    /// A fresh id, by the half of a UUIDv7 that does not tell the time.
    #[must_use]
    pub fn generate() -> Self {
        let (_, random) = Uuid::now_v7().as_u64_pair();
        Self(format!("{random:016x}"))
    }
}

/// Why a number was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("{what} must be {min} to {max}")]
pub struct NumberError {
    pub(crate) what: &'static str,
    pub(crate) min: u16,
    pub(crate) max: u16,
}

/// Declares a small whole number with limits, which are written once, here.
macro_rules! small_number {
    ($(#[$meta:meta])* $name:ident($number:tt, $repr:literal), $what:literal, $min:tt..=$max:tt) => {
        $(#[$meta])*
        #[derive(
            Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash,
            Serialize, Deserialize, ToSchema, TS,
        )]
        #[serde(try_from = $repr, into = $repr)]
        #[schema(value_type = $number, minimum = $min, maximum = $max)]
        #[ts(type = "number")]
        pub struct $name($number);

        impl $name {
            pub const MIN: Self = Self($min);
            pub const MAX: Self = Self($max);

            #[must_use]
            pub const fn get(self) -> $number {
                self.0
            }
        }

        impl TryFrom<$number> for $name {
            type Error = $crate::blocks::NumberError;

            fn try_from(number: $number) -> Result<Self, Self::Error> {
                if ($min..=$max).contains(&number) {
                    Ok(Self(number))
                } else {
                    Err($crate::blocks::NumberError { what: $what, min: $min, max: $max })
                }
            }
        }

        impl From<$name> for $number {
            fn from(number: $name) -> Self {
                number.0
            }
        }
    };
}

pub(crate) use small_number;

small_number! {
    /// How deep a block is nested.
    Indent(u8, "u8"), "indent", 0..=32
}
small_number! {
    /// The width of an image in percent of the width of the text.
    ImageWidth(u8, "u8"), "image width", 10..=100
}
small_number! {
    /// The height of what an HTML block shows, in pixels.
    HtmlHeight(u16, "u16"), "the height of an HTML block", 40..=2000
}
small_number! {
    /// How many columns or rows a table cell covers.
    CellSpan(u8, "u8"), "the span of a cell", 1..=100
}

/// One block of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct Block {
    /// `null` when the block has not been given one yet.
    pub id: Option<BlockId>,
    /// 0 for the first block, and at most one more than that of the block before: a larger one is
    /// lowered to that.
    pub indent: Indent,
    pub content: BlockContent,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum BlockContent {
    Paragraph {
        text: Vec<Inline>,
    },
    Heading {
        level: HeadingLevel,
        text: Vec<Inline>,
    },
    Bulleted {
        text: Vec<Inline>,
    },
    Numbered {
        /// The number of this item. `null` goes on from the item before, or begins at 1.
        start: Option<u32>,
        text: Vec<Inline>,
    },
    Todo {
        state: TodoState,
        text: Vec<Inline>,
    },
    Toggle {
        text: Vec<Inline>,
    },
    Quote {
        text: Vec<Inline>,
    },
    Callout {
        icon: Option<Icon>,
        color: BlockColor,
        text: Vec<Inline>,
    },
    Code {
        language: Option<CodeLanguage>,
        /// Left out, they scroll.
        #[serde(default)]
        long_lines: LongLines,
        #[schema(max_length = 8_388_608)]
        text: String,
    },
    /// HTML that is shown as a page would show it, in a frame that reaches neither this page nor the
    /// network. Scripts and styles in it run.
    Html {
        /// `null` is as high as what it shows, within limits.
        height: Option<HtmlHeight>,
        /// The source.
        #[schema(max_length = 8_388_608)]
        text: String,
    },
    Divider,
    /// The headings of the page, each as a link to it. They are not stored: whoever shows the block lists those that
    /// there are. In Markdown it is `[TOC]` on a line of its own.
    Contents,
    Image {
        /// `null` while the picture is uploaded, or when it is lost.
        file_id: Option<FileId>,
        #[schema(max_length = 8_388_608)]
        alt: String,
        width: Option<ImageWidth>,
        /// Left out, it is where the text begins.
        #[serde(default)]
        align: ImageAlign,
    },
    File {
        /// `null` while the file is uploaded, or when it is lost.
        file_id: Option<FileId>,
        #[schema(max_length = 8_388_608)]
        name: String,
    },
    /// A link to a page on a line of its own. Readers see the title that the page has for them.
    PageLink {
        page_id: PageId,
    },
    /// The rows of a database, shown in the page as its own page shows them: as a table, a board or a calendar. The
    /// block holds nothing of them. Each reader gets what they can open, and somebody who cannot open the database
    /// is told that there is something, and not what.
    Database {
        /// The page of the database.
        page_id: PageId,
        /// One of its views. `null`, or a view that is gone, is the first one.
        view_id: Option<ViewId>,
    },
    /// A line that is one link to another site, shown as a card with what the server has fetched from its
    /// address: the title, the description and a picture. The card is in the answer of `list_previews`, not here.
    /// The text is the line as somebody wrote it, all of it under that one link: with anything else in it, the
    /// block is a paragraph.
    LinkPreview {
        text: Vec<Inline>,
    },
    /// A line that is one link to a video, a map or a recording, which a reader can have played in the page.
    /// Nothing is loaded from the other site before the reader asks for it. A link that no player is known for is
    /// shown as a link. The text is as for a link preview.
    Embed {
        text: Vec<Inline>,
    },
    Table {
        rows: Vec<TableRow>,
    },
    /// Something this version does not know. It can be read, not written.
    Unsupported {
        #[schema(max_length = 8_388_608)]
        name: String,
        #[schema(max_length = 8_388_608)]
        text: String,
    },
}

/// The kinds of blocks that are a line of text. The last two are a line that is one link, and are shown as
/// something else than their text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum TextKind {
    Paragraph,
    Heading,
    Bulleted,
    Numbered,
    Todo,
    Toggle,
    Quote,
    Callout,
    LinkPreview,
    Embed,
}
words!(TextKind {
    Paragraph = "paragraph",
    Heading = "heading",
    Bulleted = "bulleted",
    Numbered = "numbered",
    Todo = "todo",
    Toggle = "toggle",
    Quote = "quote",
    Callout = "callout",
    LinkPreview = "link_preview",
    Embed = "embed",
});

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum HeadingLevel {
    One,
    Two,
    Three,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum TodoState {
    Open,
    Done,
}

/// What becomes of a line of code that is longer than its block is wide.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum LongLines {
    /// It goes on, and the block scrolls sideways.
    #[default]
    Scroll,
    /// It is broken where the block ends.
    Wrap,
}
words!(LongLines {
    Scroll = "scroll",
    Wrap = "wrap",
});

/// Where on its line a picture is that is narrower than the text.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum ImageAlign {
    /// Where the text begins: on the left, or on the right where it is read from there.
    #[default]
    Start,
    Center,
    End,
}
words!(ImageAlign {
    Start = "start",
    Center = "center",
    End = "end",
});

/// The colours of callouts, text and tags.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum BlockColor {
    Grey,
    Blue,
    Green,
    Amber,
    Rose,
    Violet,
}
words!(BlockColor {
    Grey = "grey",
    Blue = "blue",
    Green = "green",
    Amber = "amber",
    Rose = "rose",
    Violet = "violet",
});

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
pub struct TableRow {
    pub cells: Vec<TableCell>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
pub struct TableCell {
    pub kind: CellKind,
    pub columns: CellSpan,
    pub rows: CellSpan,
    pub text: Vec<Inline>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(rename_all = "snake_case")]
pub enum CellKind {
    Data,
    Header,
}

/// A piece of a line of text. Mentions and page links hold ids only: the name or title depends on
/// who reads.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, ToSchema, TS)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Inline {
    Text {
        #[schema(max_length = 8_388_608)]
        text: String,
        marks: Vec<Mark>,
    },
    LineBreak,
    Mention {
        id: Option<BlockId>,
        user_id: UserId,
    },
    PageLink {
        page_id: PageId,
    },
}

/// The look of a piece of text. A piece has each at most once, except comments.
#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Mark {
    Bold,
    Italic,
    Underline,
    Strike,
    Code,
    /// The text is a formula in the notation of LaTeX, and is shown as what it says. In Markdown it stands between
    /// `` $` `` and `` `$ ``. Text with this has no `code`.
    Math,
    Link {
        href: LinkHref,
    },
    Color {
        text: Option<BlockColor>,
        background: Option<BlockColor>,
    },
    /// Where a comment thread of the page is. Whoever writes the text keeps it or moves it, and names no
    /// thread that the page does not have: one is started with `add_comment`.
    Comment {
        thread_id: ThreadId,
    },
}

/// Something that Markdown cannot say, or a page cannot hold. The text it was about is always kept.
///
/// - `color`: colours of text, and the grey of a callout, which Markdown has as blue.
/// - `comment`: where a comment is.
/// - `image_width`.
/// - `image_align`: a picture that is not where the text begins.
/// - `html_height`.
/// - `long_lines`: code whose long lines are broken.
/// - `table_layout`: merged cells, rows of different lengths, header cells elsewhere than in the first
///   row or missing there, and tables without any cell.
/// - `nesting`: children of a block that cannot have any in Markdown, and more levels than a page has.
///   They are on a level above.
/// - `list_number`: a number that is over 999,999,999 or belongs to a to-do.
/// - `unknown_block`: a block that this version does not know. Its text is a paragraph.
/// - `address`: an address that no link can have, relative ones included.
/// - `link_title`: what a link shows when the pointer is over it.
/// - `link_definition`: an address that was defined and not used.
/// - `image`: a picture from the web or within a line, which is a link.
/// - `heading_level`: a heading below level 3, which is one of level 3.
/// - `table_alignment`.
/// - `code_info`: what stands behind the language of a code block.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, ToSchema, TS,
)]
#[serde(rename_all = "snake_case")]
pub enum MarkdownLoss {
    Color,
    Comment,
    ImageWidth,
    ImageAlign,
    HtmlHeight,
    LongLines,
    TableLayout,
    Nesting,
    ListNumber,
    UnknownBlock,
    Address,
    LinkTitle,
    LinkDefinition,
    Image,
    HeadingLevel,
    TableAlignment,
    CodeInfo,
}

/// A piece of the Markdown of a page, and what to put in its place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, ToSchema, TS)]
pub struct TextExchange {
    /// Just as `read_page` shows it, and there only once.
    #[schema(max_length = 8_388_608)]
    pub old: String,
    /// `""` takes it away.
    #[schema(max_length = 8_388_608)]
    pub new: String,
    /// `true` changes it wherever it is.
    #[serde(default, deserialize_with = "left_out")]
    pub all: bool,
}

impl TextExchange {
    /// How many one request has. Each is looked for in the whole page.
    pub const MAX_PIECES: usize = 50;
}

impl Block {
    /// A block at the top level that has no id yet.
    #[must_use]
    pub fn new(content: BlockContent) -> Self {
        Self {
            id: None,
            indent: Indent::MIN,
            content,
        }
    }
}

impl BlockContent {
    /// The kind and the text of a block that is a line of text.
    #[must_use]
    pub fn as_line(&self) -> Option<(TextKind, &[Inline])> {
        match self {
            Self::Paragraph { text } => Some((TextKind::Paragraph, text)),
            Self::Heading { text, .. } => Some((TextKind::Heading, text)),
            Self::Bulleted { text } => Some((TextKind::Bulleted, text)),
            Self::Numbered { text, .. } => Some((TextKind::Numbered, text)),
            Self::Todo { text, .. } => Some((TextKind::Todo, text)),
            Self::Toggle { text } => Some((TextKind::Toggle, text)),
            Self::Quote { text } => Some((TextKind::Quote, text)),
            Self::Callout { text, .. } => Some((TextKind::Callout, text)),
            Self::LinkPreview { text } => Some((TextKind::LinkPreview, text)),
            Self::Embed { text } => Some((TextKind::Embed, text)),
            Self::Code { .. }
            | Self::Html { .. }
            | Self::Divider
            | Self::Contents
            | Self::Image { .. }
            | Self::File { .. }
            | Self::PageLink { .. }
            | Self::Database { .. }
            | Self::Table { .. }
            | Self::Unsupported { .. } => None,
        }
    }
}

impl HeadingLevel {
    /// 1 for the largest.
    #[must_use]
    pub const fn number(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }
}

pub(crate) fn export(config: &ts_rs::Config) -> Result<(), ts_rs::ExportError> {
    Block::export_all(config)?;
    TextKind::export_all(config)
}

#[cfg(test)]
#[path = "blocks_tests.rs"]
mod tests;
