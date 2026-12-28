//! From the document to blocks.
//!
//! Reading never fails. Whatever a merge, an older version or a crafted update left in a document,
//! the page can be read, and no text is left out.

use serde::Deserialize;
use serde::de::IntoDeserializer as _;
use serde::de::value::{Error as ValueError, StrDeserializer};
use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, CellSpan, HeadingLevel, HtmlHeight, Indent, Inline,
    LinkHref, Mark, TableCell, TableRow, TextKind, ThreadId, TodoState, WebLink,
};

use super::comment::comment_mark;
use super::line::{Line, canonical_marks, clean, single_line};
use super::outline::Outline;
use crate::engine::{AttrValue, Attributes, Element, MarkName, MarkValue, Marks, Node, Tree};
use crate::schema::{AS_HTML, MarkKind, NodeKind, attribute};

/// The blocks of a document.
///
/// A missing or wrong attribute counts as its default. A node this version does not know becomes
/// [`BlockContent::Unsupported`] with the text inside it. A link to a page or a mention without a
/// valid id is left out, since there is nothing to show.
#[must_use]
pub fn read(tree: &Tree) -> Vec<Block> {
    placed(tree).into_iter().map(|(_, block)| block).collect()
}

/// The blocks, each with the index of its node.
pub(super) fn placed(tree: &Tree) -> Vec<(usize, Block)> {
    let mut outline = Outline::default();
    let block = |(place, node)| {
        let mut block = block(node)?;
        block.indent = outline.shown(block.indent);
        Some((place, block))
    };
    tree.children.iter().enumerate().filter_map(block).collect()
}

fn block(node: &Node) -> Option<Block> {
    let element = match node {
        Node::Element(element) => element,
        // No editor puts text there.
        Node::Text(_) => {
            let text = line(std::slice::from_ref(node));
            let is_empty = text.is_empty();
            return (!is_empty).then(|| Block::new(BlockContent::Paragraph { text }));
        }
        Node::Foreign => return None,
    };
    let attributes = Reader(&element.attributes);
    Some(Block {
        id: attributes.parsed(attribute::ID),
        indent: stored_indent(&element.attributes),
        content: content(element, attributes)?,
    })
}

/// The indent that is in the document, which can be deeper than the block is shown.
pub(super) fn stored_indent(attributes: &Attributes) -> Indent {
    let value = match attributes.get(attribute::INDENT) {
        Some(AttrValue::Number(number)) => number.as_f64(),
        Some(AttrValue::Null | AttrValue::Bool(_) | AttrValue::Text(_) | AttrValue::Opaque(_))
        | None => 0.0,
    };
    // The largest whole number that it reaches, as in the editor.
    (0..=Indent::MAX.get())
        .rev()
        .find(|indent| f64::from(*indent) <= value)
        .and_then(|indent| Indent::try_from(indent).ok())
        .unwrap_or(Indent::MIN)
}

fn content(element: &Element, attributes: Reader<'_>) -> Option<BlockContent> {
    let unsupported = || BlockContent::Unsupported {
        name: single_line(&element.name),
        text: text_below(&element.children),
    };
    let Some(kind) = NodeKind::from_name(&element.name) else {
        return Some(unsupported());
    };
    let leaf = match kind {
        NodeKind::TextBlock => return Some(text_block(element, attributes)),
        NodeKind::CodeBlock => {
            let text = text_below(&element.children);
            return Some(match attributes.text(attribute::VIEW) {
                Some(AS_HTML) => BlockContent::Html {
                    height: attributes
                        .whole(attribute::HEIGHT)
                        .and_then(|height| u16::try_from(height).ok())
                        .and_then(|height| HtmlHeight::try_from(height).ok()),
                    text,
                },
                // An unknown way to show it, from a newer version, is still code.
                Some(_) | None => BlockContent::Code {
                    language: attributes.parsed(attribute::LANGUAGE),
                    text,
                },
            });
        }
        NodeKind::Table => {
            let rows = element.children.iter().filter_map(row).collect();
            return Some(BlockContent::Table { rows });
        }
        NodeKind::Divider => Some(BlockContent::Divider),
        NodeKind::Image => Some(BlockContent::Image {
            file_id: attributes.id(attribute::FILE_ID),
            alt: attributes.line(attribute::ALT),
            width: attributes.small(attribute::WIDTH),
        }),
        NodeKind::File => Some(BlockContent::File {
            file_id: attributes.id(attribute::FILE_ID),
            name: attributes.line(attribute::NAME),
        }),
        NodeKind::PageBlock => attributes
            .id(attribute::PAGE_ID)
            .map(|page_id| BlockContent::PageLink { page_id }),
        // Only a crafted update puts these at the top.
        NodeKind::TableRow
        | NodeKind::TableCell
        | NodeKind::TableHeader
        | NodeKind::HardBreak
        | NodeKind::Mention
        | NodeKind::PageLink => return Some(unsupported()),
    };
    // Neither does an editor put text into one of the others.
    match text_below(&element.children).is_empty() {
        true => leaf,
        false => Some(unsupported()),
    }
}

fn text_block(element: &Element, attributes: Reader<'_>) -> BlockContent {
    let text = line(&element.children);
    match attributes
        .word(attribute::KIND)
        .unwrap_or(TextKind::Paragraph)
    {
        TextKind::Paragraph => BlockContent::Paragraph { text },
        TextKind::Heading => BlockContent::Heading {
            level: match attributes.whole(attribute::LEVEL) {
                Some(1) => HeadingLevel::One,
                Some(2) => HeadingLevel::Two,
                Some(_) | None => HeadingLevel::Three,
            },
            text,
        },
        TextKind::Bulleted => BlockContent::Bulleted { text },
        TextKind::Numbered => BlockContent::Numbered {
            start: attributes
                .whole(attribute::START)
                .and_then(|start| u32::try_from(start).ok()),
            text,
        },
        TextKind::Todo => BlockContent::Todo {
            state: match attributes.0.get(attribute::CHECKED) {
                Some(AttrValue::Bool(true)) => TodoState::Done,
                Some(_) | None => TodoState::Open,
            },
            text,
        },
        TextKind::Toggle => BlockContent::Toggle { text },
        TextKind::Quote => BlockContent::Quote { text },
        TextKind::Callout => BlockContent::Callout {
            icon: attributes.parsed(attribute::ICON),
            color: attributes
                .word(attribute::COLOR)
                .unwrap_or(BlockColor::Grey),
            text,
        },
        // A line that is more than its link is a line.
        TextKind::LinkPreview => match only_link(&text) {
            Some(href) => BlockContent::LinkPreview { href },
            None => BlockContent::Paragraph { text },
        },
        TextKind::Embed => match only_link(&text) {
            Some(href) => BlockContent::Embed { href },
            None => BlockContent::Paragraph { text },
        },
    }
}

/// The address of a line that is one link to another site and nothing else: there is text, and every letter of
/// it is under that link, but for spaces beside it, which a person leaves there while typing. What the text says
/// and how it looks is not shown by a block that shows the link as something else, and neither is a comment on it.
fn only_link(line: &[Inline]) -> Option<WebLink> {
    let mut links = line.iter().filter_map(|inline| match inline {
        Inline::Text { text, marks } => match link_under(marks) {
            None if text.chars().all(|letter| letter == ' ') => None,
            link => Some(link),
        },
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => Some(None),
    });
    let first = links.next()??;
    links.all(|link| link == Some(first)).then(|| first.web())?
}

/// The address that a block is one link to, whether it shows that link as something else or as its line.
pub(super) fn one_link(content: &BlockContent) -> Option<WebLink> {
    match (content.as_shown_link(), content.as_line()) {
        (Some((_, href)), _) => Some(href.clone()),
        (None, Some((_, line))) => only_link(line),
        (None, None) => None,
    }
}

fn link_under(marks: &[Mark]) -> Option<&LinkHref> {
    marks.iter().find_map(|mark| match mark {
        Mark::Link { href } => Some(href),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Color { .. }
        | Mark::Comment { .. } => None,
    })
}

/// A row of a table. Text that is not in a cell gets one.
fn row(node: &Node) -> Option<TableRow> {
    let is_row = |element: &Element| NodeKind::from_name(&element.name) == Some(NodeKind::TableRow);
    let cells: Vec<_> = match node {
        Node::Element(element) if is_row(element) => {
            let cells = element.children.iter().filter_map(cell).collect();
            return Some(TableRow { cells });
        }
        Node::Element(_) | Node::Text(_) => stray_cell(node).into_iter().collect(),
        Node::Foreign => return None,
    };
    (!cells.is_empty()).then_some(TableRow { cells })
}

fn cell(node: &Node) -> Option<TableCell> {
    let Node::Element(element) = node else {
        return stray_cell(node);
    };
    let kind = match NodeKind::from_name(&element.name) {
        Some(NodeKind::TableCell) => CellKind::Data,
        Some(NodeKind::TableHeader) => CellKind::Header,
        Some(_) | None => return stray_cell(node),
    };
    let attributes = Reader(&element.attributes);
    let span = |name| attributes.small(name).unwrap_or(CellSpan::MIN);
    Some(TableCell {
        kind,
        columns: span(attribute::COLUMNS),
        rows: span(attribute::ROWS),
        text: line(&element.children),
    })
}

fn stray_cell(node: &Node) -> Option<TableCell> {
    let text = line(std::slice::from_ref(node));
    (!text.is_empty()).then_some(TableCell {
        kind: CellKind::Data,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text,
    })
}

fn line(nodes: &[Node]) -> Vec<Inline> {
    let mut line = Line::default();
    append(&mut line, nodes);
    line.finish()
}

/// Recursion is safe here and below: no document in an engine nests deeper than its limit.
fn append(line: &mut Line, nodes: &[Node]) {
    for node in nodes {
        match node {
            Node::Text(runs) => {
                for run in runs {
                    line.push_text(&run.text, &marks(&run.marks));
                }
            }
            Node::Element(element) => {
                if let Some(inline) = inline(element) {
                    line.push(inline);
                }
                // There is only text if it is something else than expected.
                append(line, &element.children);
            }
            Node::Foreign => {}
        }
    }
}

pub(super) fn inline(element: &Element) -> Option<Inline> {
    let attributes = Reader(&element.attributes);
    match NodeKind::from_name(&element.name)? {
        NodeKind::HardBreak => Some(Inline::LineBreak),
        NodeKind::Mention => Some(Inline::Mention {
            id: attributes.parsed(attribute::ID),
            user_id: attributes.id(attribute::USER_ID)?,
        }),
        NodeKind::PageLink => Some(Inline::PageLink {
            page_id: attributes.id(attribute::PAGE_ID)?,
        }),
        NodeKind::TextBlock
        | NodeKind::CodeBlock
        | NodeKind::Divider
        | NodeKind::Image
        | NodeKind::File
        | NodeKind::PageBlock
        | NodeKind::Table
        | NodeKind::TableRow
        | NodeKind::TableCell
        | NodeKind::TableHeader => None,
    }
}

/// The marks this version knows. One with a wrong attribute, such as a link that is not allowed,
/// is left out, and the text stays.
pub(super) fn marks(marks: &Marks) -> Vec<Mark> {
    let marks = marks.iter().filter_map(|(name, value)| mark(name, value));
    canonical_marks(marks.collect())
}

/// `None` for a mark that this version does not know, or one with a wrong attribute.
pub(super) fn mark(name: &MarkName, value: &MarkValue) -> Option<Mark> {
    let none = Attributes::new();
    let attributes = Reader(match value {
        MarkValue::Attributes(attributes) => attributes,
        MarkValue::Opaque(_) => &none,
    });
    Some(match MarkKind::from_name(name.mark_type())? {
        MarkKind::Bold => Mark::Bold,
        MarkKind::Italic => Mark::Italic,
        MarkKind::Underline => Mark::Underline,
        MarkKind::Strike => Mark::Strike,
        MarkKind::Code => Mark::Code,
        MarkKind::Link => Mark::Link {
            href: LinkHref::parse(attributes.text(attribute::HREF)?).ok()?,
        },
        MarkKind::Color => Mark::Color {
            text: attributes.word(attribute::TEXT),
            background: attributes.word(attribute::BACKGROUND),
        },
        MarkKind::Comment => Mark::Comment {
            thread_id: attributes.thread(name)?,
        },
    })
}

/// All the text in and below `nodes`, without marks. The text of an element is on lines of its own.
fn text_below(nodes: &[Node]) -> String {
    let text = |node: &Node| match node {
        Node::Text(runs) => runs.iter().map(|run| run.text.as_str()).collect(),
        Node::Element(element) => text_below(&element.children),
        Node::Foreign => String::new(),
    };
    let mut texts = nodes.iter().map(text).filter(|text| !text.is_empty());
    let Some(first) = texts.next() else {
        return String::new();
    };
    let text = texts.fold(first, |all, text| all + "\n" + &text);
    clean(&text).into_owned()
}

/// The id in an attribute of a node, if it is one.
pub(super) fn element_id<'a, T: Deserialize<'a>>(element: &'a Element, name: &str) -> Option<T> {
    Reader(&element.attributes).id(name)
}

/// Reads attributes. One with a wrong value is the same as none.
#[derive(Clone, Copy)]
struct Reader<'a>(&'a Attributes);

impl<'a> Reader<'a> {
    fn text(self, name: &str) -> Option<&'a str> {
        self.0.get(name)?.as_text()
    }

    fn line(self, name: &str) -> String {
        self.text(name).map(single_line).unwrap_or_default()
    }

    /// One of our validated texts.
    fn parsed<T: TryFrom<String>>(self, name: &str) -> Option<T> {
        T::try_from(self.text(name)?.to_owned()).ok()
    }

    /// One of our enums.
    fn word<T: TryFrom<&'a str>>(self, name: &str) -> Option<T> {
        T::try_from(self.text(name)?).ok()
    }

    /// One of our ids, in the form that they have on the wire.
    fn id<T: Deserialize<'a>>(self, name: &str) -> Option<T> {
        let text: StrDeserializer<'a, ValueError> = self.text(name)?.into_deserializer();
        T::deserialize(text).ok()
    }

    /// The thread of the comment mark `name`, only if the mark is the one that the server writes for it, to
    /// the letter. A thread has that one name, and a mark with its id under another name, in another spelling
    /// or with more in it is no mark of the thread.
    fn thread(self, name: &MarkName) -> Option<ThreadId> {
        let id: ThreadId = self.id(attribute::THREAD_ID)?;
        let ours = comment_mark(id);
        (*name == ours.name && *self.0 == ours.attributes).then_some(id)
    }

    fn whole(self, name: &str) -> Option<i64> {
        match self.0.get(name)? {
            AttrValue::Number(number) => number.as_i64(),
            AttrValue::Null | AttrValue::Bool(_) | AttrValue::Text(_) | AttrValue::Opaque(_) => {
                None
            }
        }
    }

    fn small<T: TryFrom<u8>>(self, name: &str) -> Option<T> {
        T::try_from(u8::try_from(self.whole(name)?).ok()?).ok()
    }
}
