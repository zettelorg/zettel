//! From blocks to nodes of the document.

use std::collections::HashSet;
use std::slice;

use zettel_api::{
    Block, BlockColor, BlockContent, BlockId, CellKind, CellSpan, ImageAlign, Indent, Inline,
    LongLines, Mark, TableCell, TableRow, TextKind, ThreadId, TodoState,
};

use super::comment::comment_mark;
use super::lines::lines;
use super::outline::canonical;
use super::unknown::Unknown;
use crate::engine::{
    AttrValue, Attributes, Element, MarkName, MarkValue, Marks, Node, Number, TextRun,
};
use crate::schema::{AS_HTML, MarkKind, NodeKind, attribute};

/// The comments that a page has already and may keep.
pub(super) type Threads<'a> = HashSet<&'a ThreadId>;

/// The comment threads that a page has, by what is stored about them, whether or not any of its words carry
/// their marks now. Whoever writes blocks may name these, so a thread that lost its words can be put back on
/// them, and a mark that names none of them is the mark of no thread.
///
/// Only threads of the one page belong in it: a thread is of its page.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct KnownThreads(HashSet<ThreadId>);

impl KnownThreads {
    pub(super) fn set(&self) -> Threads<'_> {
        self.0.iter().collect()
    }
}

impl FromIterator<ThreadId> for KnownThreads {
    fn from_iter<T: IntoIterator<Item = ThreadId>>(threads: T) -> Self {
        Self(threads.into_iter().collect())
    }
}

pub(super) fn threads(blocks: &[Block]) -> Threads<'_> {
    let lines = blocks.iter().flat_map(|block| lines(&block.content));
    let inlines = lines.flatten();
    let marks = inlines.flat_map(|inline| match inline {
        Inline::Text { marks, .. } => marks.as_slice(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => &[],
    });
    marks
        .filter_map(|mark| match mark {
            Mark::Comment { thread_id } => Some(thread_id),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math
            | Mark::Link { .. }
            | Mark::Color { .. } => None,
        })
        .collect()
}

/// Why blocks cannot be written. Both kinds of content can be read, and stay in a page as long as
/// nothing changes them.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum WriteError {
    /// `block` counts from 0.
    #[error(
        "block {block} is something this version does not know ({name:?}); it can only be read"
    )]
    Unsupported { block: usize, name: String },
    #[error("block {block} has a comment; comments can only be read")]
    Comment { block: usize },
}

/// Something of a block that cannot be written.
#[derive(Debug)]
pub(super) enum ReadOnly {
    Unsupported { name: String },
    Comment,
}

impl ReadOnly {
    pub(super) fn at(self, block: usize) -> WriteError {
        match self {
            Self::Unsupported { name } => WriteError::Unsupported { block, name },
            Self::Comment => WriteError::Comment { block },
        }
    }
}

/// The nodes of blocks, to insert into the document of a page. The engine has to be set up with
/// [`engine_config`](crate::schema::engine_config), which adds the empty texts that some need.
///
/// Every block without an id gets one, and so does each further block with the same id. Attributes
/// at their default are left out.
///
/// # Errors
///
/// When a block has content that can only be read.
pub fn write(blocks: &[Block]) -> Result<Vec<Node>, WriteError> {
    write_inside(blocks, Indent::MIN)
}

/// The same for blocks that are put inside of something on a page, such as a toggle: `depth` is the indent of what is
/// directly in there. How deep the blocks are in one another is said by their own indents, from 0.
///
/// # Errors
///
/// As [`write()`].
pub fn write_inside(blocks: &[Block], depth: Indent) -> Result<Vec<Node>, WriteError> {
    let mut blocks = canonical(blocks);
    for block in &mut blocks {
        let indent = block.indent.get().saturating_add(depth.get());
        block.indent = Indent::try_from(indent).unwrap_or(Indent::MAX);
    }
    let blocks = blocks.iter().enumerate();
    let threads = Threads::new();
    blocks
        .map(|(place, block)| node(place, block, &threads))
        .collect()
}

/// The one rule for content that can only be read: it stays on a page that has it, and nobody brings it there.
/// [`replace`](super::replace()) asks it before anything else, and whoever has the blocks of a page alone asks it here,
/// and is told the same. What only the document of a page can say comes after that: whether a block can be moved.
///
/// The page has each block once. So of the blocks that read the same and can only be read, no more may be wanted
/// than are there: one more would have to be written. A block that the page has under the same id is that one,
/// before any other that reads the same. And a block of the page whose id another wanted block has is given to
/// none that reads the same: it is the one with its id, or it goes.
///
/// # Errors
///
/// For the first block with such content for which the page has none left.
pub fn check_new(current: &[Block], wanted: &[Block]) -> Result<(), WriteError> {
    check_new_among(current, wanted, &KnownThreads::default())
}

/// The same for a page whose threads are `known`: a comment can be written if the page has its mark, or if its
/// thread is one of them.
///
/// # Errors
///
/// As [`check_new`].
pub fn check_new_among(
    current: &[Block],
    wanted: &[Block],
    known: &KnownThreads,
) -> Result<(), WriteError> {
    // As they would be on the page: a comment on no text is none, and an id is that of the first block with it.
    threads_to_write(current, &canonical(wanted), known).map(drop)
}

/// The same for blocks that are [`canonical`] already. It gives the threads that they may name: those whose mark
/// the page has, whatever it names, and the `known` ones.
pub(super) fn threads_to_write<'a>(
    current: &'a [Block],
    wanted: &[Block],
    known: &'a KnownThreads,
) -> Result<Threads<'a>, WriteError> {
    let mut threads_there = threads(current);
    threads_there.extend(known.set());
    let is_new = |block: &Block| {
        let has_comments = !threads(slice::from_ref(block)).is_subset(&threads_there);
        has_comments || unknown_name(block).is_some()
    };
    let looked_at = wanted.iter().enumerate();
    let looked_at: Vec<(usize, &Block)> = looked_at.filter(|(_, block)| is_new(block)).collect();
    let mut unknown = Unknown::on(current);
    let stays = looked_at.iter().map(|(_, block)| unknown.take(block));
    let stays: Vec<bool> = stays.map(|stays| stays.is_some()).collect();
    unknown.set_aside(wanted.iter().filter_map(|block| block.id.as_ref()));
    for ((place, block), stays) in looked_at.iter().zip(stays) {
        let is_there = stays || unknown.take_alike(&block.content);
        if let Some(name) = unknown_name(block).filter(|_| !is_there) {
            let name = name.to_owned();
            return Err(ReadOnly::Unsupported { name }.at(*place));
        }
        if !threads(slice::from_ref(block)).is_subset(&threads_there) {
            return Err(ReadOnly::Comment.at(*place));
        }
    }
    Ok(threads_there)
}

/// The name of a block that this version does not know.
fn unknown_name(block: &Block) -> Option<&str> {
    if let BlockContent::Unsupported { name, .. } = &block.content {
        Some(name)
    } else {
        None
    }
}

pub(super) fn node(place: usize, block: &Block, threads: &Threads<'_>) -> Result<Node, WriteError> {
    let body = body(&block.content, threads).map_err(|read_only| read_only.at(place))?;
    let mut attributes = own_attributes(&block.content);
    let id = block.id.clone().unwrap_or_else(BlockId::generate);
    attributes.insert(attribute::ID.to_owned(), id.as_str().into());
    if block.indent.get() > 0 {
        let indent = i32::from(block.indent.get()).into();
        attributes.insert(attribute::INDENT.to_owned(), indent);
    }
    Ok(Node::Element(Element {
        attributes,
        children: body,
        ..Element::new(node_name(&block.content))
    }))
}

/// The name of a block's node. That of an unsupported one is its own.
pub(super) fn node_name(content: &BlockContent) -> &str {
    let kind = match content {
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Callout { .. } => NodeKind::TextBlock,
        BlockContent::Code { .. } | BlockContent::Html { .. } => NodeKind::CodeBlock,
        BlockContent::Divider => NodeKind::Divider,
        BlockContent::Contents => NodeKind::Contents,
        BlockContent::Image { .. } => NodeKind::Image,
        BlockContent::File { .. } => NodeKind::File,
        BlockContent::PageLink { .. } => NodeKind::PageBlock,
        BlockContent::Database { .. } => NodeKind::DatabaseBlock,
        BlockContent::Table { .. } => NodeKind::Table,
        BlockContent::Unsupported { name, .. } => return name,
    };
    kind.name()
}

/// Collects attributes that are not at their default.
#[derive(Default)]
struct Writer(Attributes);

impl Writer {
    fn with(mut self, name: &str, value: Option<impl Into<AttrValue>>) -> Self {
        if let Some(value) = value {
            self.0.insert(name.to_owned(), value.into());
        }
        self
    }

    fn text(self, name: &str, value: &str) -> Self {
        self.with(name, Some(value).filter(|text| !text.is_empty()))
    }
}

/// The attributes that make up the content of a block: all but its id and indent.
pub(super) fn own_attributes(content: &BlockContent) -> Attributes {
    let attributes = Writer::default();
    let kind = content.as_line().map(|(kind, _)| kind);
    let attributes = attributes.with(
        attribute::KIND,
        kind.filter(|kind| *kind != TextKind::Paragraph)
            .map(TextKind::as_str),
    );
    let attributes = match content {
        BlockContent::Heading { level, .. } => {
            attributes.with(attribute::LEVEL, Some(i32::from(level.number())))
        }
        BlockContent::Numbered { start, .. } => {
            let start = start.and_then(|start| Number::new(f64::from(start)));
            attributes.with(attribute::START, start.map(AttrValue::Number))
        }
        BlockContent::Todo { state, .. } => attributes.with(
            attribute::CHECKED,
            (*state == TodoState::Done).then_some(true),
        ),
        BlockContent::Callout { icon, color, .. } => attributes
            .with(attribute::ICON, icon.as_ref().map(|icon| icon.as_str()))
            .with(
                attribute::COLOR,
                (*color != BlockColor::Grey).then_some(color.as_str()),
            ),
        BlockContent::Code {
            language,
            long_lines,
            ..
        } => attributes
            .with(
                attribute::LANGUAGE,
                language.as_ref().map(|language| language.as_str()),
            )
            .with(
                attribute::LONG_LINES,
                (*long_lines != LongLines::Scroll).then_some(long_lines.as_str()),
            ),
        BlockContent::Html { height, .. } => attributes
            .with(attribute::LANGUAGE, Some(AS_HTML))
            .with(attribute::VIEW, Some(AS_HTML))
            .with(
                attribute::HEIGHT,
                height.map(|height| i32::from(height.get())),
            ),
        BlockContent::Image {
            file_id,
            alt,
            width,
            align,
        } => attributes
            .with(attribute::FILE_ID, file_id.map(|id| id.0.to_string()))
            .text(attribute::ALT, alt)
            .with(attribute::WIDTH, width.map(|width| i32::from(width.get())))
            .with(
                attribute::ALIGN,
                (*align != ImageAlign::Start).then_some(align.as_str()),
            ),
        BlockContent::File { file_id, name } => attributes
            .with(attribute::FILE_ID, file_id.map(|id| id.0.to_string()))
            .text(attribute::NAME, name),
        BlockContent::PageLink { page_id } => {
            attributes.with(attribute::PAGE_ID, Some(page_id.0.to_string()))
        }
        BlockContent::Database { page_id, view_id } => attributes
            .with(attribute::PAGE_ID, Some(page_id.0.to_string()))
            .with(attribute::VIEW_ID, view_id.map(|id| id.0.to_string())),
        BlockContent::Paragraph { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Divider
        | BlockContent::Contents
        | BlockContent::Table { .. }
        | BlockContent::Unsupported { .. } => attributes,
    };
    attributes.0
}

/// The children of a block's node.
pub(super) fn body(content: &BlockContent, threads: &Threads<'_>) -> Result<Vec<Node>, ReadOnly> {
    if let Some((_, text)) = content.as_line() {
        return line(text, threads);
    }
    match content {
        BlockContent::Code { text, .. } | BlockContent::Html { text, .. } => {
            Ok(vec![TextRun::new(text).into()])
        }
        BlockContent::Table { rows } => rows.iter().map(|cells| row(cells, threads)).collect(),
        BlockContent::Unsupported { name, .. } => Err(ReadOnly::Unsupported { name: name.clone() }),
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Divider
        | BlockContent::Contents
        | BlockContent::Image { .. }
        | BlockContent::File { .. }
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. } => Ok(Vec::new()),
    }
}

pub(super) fn row(row: &TableRow, threads: &Threads<'_>) -> Result<Node, ReadOnly> {
    let cells = row.cells.iter().map(|content| cell(content, threads));
    let cells = cells.collect::<Result<_, _>>()?;
    Ok(Node::Element(Element {
        children: cells,
        ..Element::new(NodeKind::TableRow.name())
    }))
}

pub(super) fn cell(cell: &TableCell, threads: &Threads<'_>) -> Result<Node, ReadOnly> {
    let kind = match cell.kind {
        CellKind::Data => NodeKind::TableCell,
        CellKind::Header => NodeKind::TableHeader,
    };
    Ok(Node::Element(Element {
        attributes: cell_attributes(cell),
        children: line(&cell.text, threads)?,
        ..Element::new(kind.name())
    }))
}

pub(super) fn cell_attributes(cell: &TableCell) -> Attributes {
    let span = |span: CellSpan| (span != CellSpan::MIN).then(|| i32::from(span.get()));
    let attributes = Writer::default()
        .with(attribute::COLUMNS, span(cell.columns))
        .with(attribute::ROWS, span(cell.rows));
    attributes.0
}

pub(super) fn line(inlines: &[Inline], threads: &Threads<'_>) -> Result<Vec<Node>, ReadOnly> {
    let mut nodes = Vec::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, marks } => {
                let run = TextRun {
                    text: text.clone(),
                    marks: write_marks(marks, threads)?,
                };
                match nodes.last_mut() {
                    Some(Node::Text(runs)) => runs.push(run),
                    Some(Node::Element(_) | Node::Foreign) | None => nodes.push(run.into()),
                }
            }
            Inline::LineBreak => nodes.push(Element::new(NodeKind::HardBreak.name()).into()),
            Inline::Mention { id, user_id } => {
                let id = id.clone().unwrap_or_else(BlockId::generate);
                let mention = Element::new(NodeKind::Mention.name())
                    .with_attribute(attribute::ID, id.as_str())
                    .with_attribute(attribute::USER_ID, user_id.0.to_string());
                nodes.push(mention.into());
            }
            Inline::PageLink { page_id } => {
                let link = Element::new(NodeKind::PageLink.name())
                    .with_attribute(attribute::PAGE_ID, page_id.0.to_string());
                nodes.push(link.into());
            }
        }
    }
    Ok(nodes)
}

pub(super) fn write_marks(marks: &[Mark], threads: &Threads<'_>) -> Result<Marks, ReadOnly> {
    let mut written = Marks::new();
    for mark in marks {
        let color = |color: &Option<BlockColor>| {
            color.map_or(AttrValue::Null, |color| color.as_str().into())
        };
        let (kind, attributes) = match mark {
            Mark::Bold => (MarkKind::Bold, vec![]),
            Mark::Italic => (MarkKind::Italic, vec![]),
            Mark::Underline => (MarkKind::Underline, vec![]),
            Mark::Strike => (MarkKind::Strike, vec![]),
            Mark::Code => (MarkKind::Code, vec![]),
            Mark::Math => (MarkKind::Math, vec![]),
            Mark::Link { href } => (
                MarkKind::Link,
                vec![(attribute::HREF, href.as_str().into())],
            ),
            // An editor writes all attributes of a mark, also those at their default.
            Mark::Color { text, background } => (
                MarkKind::Color,
                vec![
                    (attribute::TEXT, color(text)),
                    (attribute::BACKGROUND, color(background)),
                ],
            ),
            Mark::Comment { thread_id } if threads.contains(thread_id) => {
                // The one mark that can be on the same text twice.
                let comment = comment_mark(*thread_id);
                written.insert(comment.name, MarkValue::Attributes(comment.attributes));
                continue;
            }
            Mark::Comment { .. } => return Err(ReadOnly::Comment),
        };
        let attributes = attributes
            .into_iter()
            .map(|(name, value)| (name.to_owned(), value));
        written.insert(
            MarkName::plain(kind.name()),
            MarkValue::Attributes(attributes.collect()),
        );
    }
    Ok(written)
}
