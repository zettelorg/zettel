//! From blocks to Markdown.

use zettel_api::{
    Block, BlockColor, BlockContent, HeadingLevel, ImageAlign, Indent, Inline, LinkTarget,
    LongLines, Mark, MarkdownLoss, TableRow, TextKind, TodoState,
};

use super::escape::{Position, longest_run, push_address, push_text};
use super::names::Book;
use super::spans::{Place, line, page_link, titled};
use super::table::{MAX_FILLERS, table};
use super::{
    CONTENTS, HTML_BLOCK, ICON, Losses, Names, NamesFingerprint, Places, SEPARATOR, shown, toggle,
};
use crate::blocks::{Line, ListNumber, ListNumbers, ListPlace, OneLink, canonical};

/// The largest number that a list item can have in Markdown.
const MAX_NUMBER: u32 = 999_999_999;

/// Stands for the text of a block that has none. Its children would be read as its text otherwise,
/// and the box of a to-do as well.
const EMPTY: &str = "<br>";

/// Blocks as Markdown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rendered {
    pub markdown: String,
    pub lost: Losses,
    /// Of the names in it. Whoever writes the page back as a whole has to have read today's.
    pub names: NamesFingerprint,
    /// Where its blocks begin, from top to bottom.
    pub(super) starts: Vec<Start>,
}

/// A place between two blocks: the beginning of a line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Start {
    /// In bytes.
    pub(super) at: usize,
    /// Where the text before it ends. An empty line can be between the two.
    pub(super) before: usize,
    /// The number of the block that begins here. The line that ends a toggle is the toggle's.
    pub(super) block: usize,
}

/// Why there is no Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum RenderError {
    /// Short lines of code inside many quotes take far more room than in a page.
    #[error("the Markdown would have more than {max} bytes")]
    TooLong { max: usize },
    /// Markdown has a cell for every place in a table.
    #[error("the tables have more than {max} places that are merged into a cell or have none")]
    TooManyFillers { max: usize },
}

/// Writes blocks as Markdown that [`parse`](super::parse()) reads as the same blocks, but for their
/// ids and what is [lost](Rendered::lost). Even of a block that cannot be shown at all, an empty one
/// is there.
///
/// # Errors
///
/// When the Markdown would be longer than 64 MiB, or a table has too many merged cells.
pub fn render(blocks: &[Block], names: &Names) -> Result<Rendered, RenderError> {
    render_at(blocks, names, &Places::default())
}

/// The same for somebody who reads the Markdown outside of Zettel: a link to a page or a file that has a
/// place in `places` leads there. What [`parse`](super::parse()) makes of such Markdown has lost those links.
///
/// # Errors
///
/// As [`render`].
pub fn render_at(
    blocks: &[Block],
    names: &Names,
    places: &Places,
) -> Result<Rendered, RenderError> {
    let blocks = canonical(blocks);
    let mut writer = Writer {
        out: String::new(),
        starts: Vec::new(),
        current: 0,
        prefix: String::new(),
        hosts: Vec::new(),
        numbers: ListNumbers::default(),
        shown_numbers: ListNumbers::default(),
        parentheses: Vec::new(),
        after_item: false,
        book: Book { names, places },
        lost: Losses::new(),
        max: 64 << 20,
        fillers: MAX_FILLERS,
    };
    for (number, block) in blocks.iter().enumerate() {
        writer.current = number;
        writer.block(block)?;
    }
    writer.close_hosts(0);
    if !writer.out.is_empty() {
        writer.out.push('\n');
    }
    Ok(Rendered {
        markdown: writer.out,
        lost: writer.lost,
        names: names.fingerprint(&blocks),
        starts: writer.starts,
    })
}

/// An open block whose children are inside it in Markdown too.
struct Host {
    indent: u8,
    /// Its number among the blocks.
    block: usize,
    /// The length of the prefix outside of it.
    outside: usize,
    is_toggle: bool,
}

/// How a block with text of its own and children inside is written.
struct Shape {
    /// In front of the text.
    marker: String,
    /// In front of every other line inside the block.
    inside: String,
    /// Whether it can stand right below the line of an item.
    is_tight: bool,
    is_item: bool,
}

impl Shape {
    fn item(marker: &str, inside: usize) -> Self {
        Self {
            marker: marker.to_owned(),
            inside: " ".repeat(inside),
            is_tight: true,
            is_item: true,
        }
    }

    fn quote(first_line: &str) -> Self {
        Self {
            marker: format!("> {first_line}"),
            inside: "> ".to_owned(),
            is_tight: false,
            is_item: false,
        }
    }
}

/// What of the look of a block Markdown has no word for.
fn lost_look(content: &BlockContent) -> [Option<MarkdownLoss>; 2] {
    match content {
        BlockContent::Code { long_lines, .. } => {
            let is_broken = *long_lines != LongLines::Scroll;
            [is_broken.then_some(MarkdownLoss::LongLines), None]
        }
        BlockContent::Html { height, .. } => [height.map(|_| MarkdownLoss::HtmlHeight), None],
        BlockContent::Image { width, align, .. } => [
            width.map(|_| MarkdownLoss::ImageWidth),
            (*align != ImageAlign::Start).then_some(MarkdownLoss::ImageAlign),
        ],
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::Divider
        | BlockContent::Contents
        | BlockContent::File { .. }
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Table { .. }
        | BlockContent::Unsupported { .. } => [None, None],
    }
}

struct Writer<'a> {
    /// Its last line has no line end yet.
    out: String,
    /// See [`Rendered::starts`].
    starts: Vec<Start>,
    /// The number of the block whose lines are written.
    current: usize,
    /// What every line inside the open blocks starts with.
    prefix: String,
    hosts: Vec<Host>,
    numbers: ListNumbers,
    /// The same for the levels that there are in Markdown.
    shown_numbers: ListNumbers,
    /// For each level, whether its last list had `1)` instead of `1.`. Two lists in a row have to
    /// differ in this, or they are one.
    parentheses: Vec<bool>,
    /// Whether the last line is that of a list item with text.
    after_item: bool,
    book: Book<'a>,
    lost: Losses,
    max: usize,
    /// How many places of tables without a cell can still be written.
    fillers: usize,
}

impl Writer<'_> {
    fn block(&mut self, block: &Block) -> Result<(), RenderError> {
        let indent = block.indent.get();
        self.close_hosts(indent);
        if usize::from(indent) > self.hosts.len() {
            self.lost.insert(MarkdownLoss::Nesting);
        }
        let look = lost_look(&block.content);
        self.lost.extend(look.into_iter().flatten());
        let shown = self.shown_number(block);
        match &block.content {
            BlockContent::Paragraph { text } => self.paragraph(text),
            BlockContent::Heading { level, text } => self.heading(*level, text),
            BlockContent::Bulleted { text } => {
                self.host(indent, &Shape::item("- ", 2), text, EMPTY);
            }
            BlockContent::Numbered { text, .. } => {
                let shape = shown.map(|item| self.numbered(item));
                let shape = shape.unwrap_or_else(|| Shape::item("- ", 2));
                self.host(indent, &shape, text, EMPTY);
            }
            BlockContent::Todo { state, text } => {
                let marker = match state {
                    TodoState::Open => "- [ ] ",
                    TodoState::Done => "- [x] ",
                };
                self.host(indent, &Shape::item(marker, 2), text, EMPTY);
            }
            BlockContent::Toggle { text } => self.toggle(indent, text),
            BlockContent::Quote { text } => {
                self.host(indent, &Shape::quote(""), text, EMPTY);
            }
            BlockContent::Callout { icon, color, text } => {
                let mut first_line = format!("[!{}]\n", self.alert(*color));
                if let Some(icon) = icon {
                    push_text(&mut first_line, icon.as_str(), Position::ALONE);
                    first_line.push_str(ICON);
                    first_line.push(' ');
                }
                // An icon is enough to show where the text would be.
                let empty = if icon.is_some() { "" } else { EMPTY };
                self.host(indent, &Shape::quote(&first_line), text, empty);
            }
            BlockContent::Code { language, text, .. } => {
                let language = language.as_ref().map_or("", |language| language.as_str());
                self.code(language, text)?;
            }
            BlockContent::Html { text, .. } => {
                self.code(HTML_BLOCK, text)?;
            }
            BlockContent::Divider => self.add("---"),
            BlockContent::Contents => self.add(CONTENTS),
            BlockContent::Image { file_id, alt, .. } => {
                let address = file_id.map(|file| self.book.places.file(file));
                self.add(&format!("!{}", file_link(alt, address.as_deref())));
            }
            BlockContent::File { file_id, name } => {
                let address = file_id.map(|file| self.book.places.file(file));
                self.add(&file_link(name, address.as_deref()));
            }
            BlockContent::PageLink { page_id } => self.add(&page_link(*page_id, None, self.book)),
            BlockContent::Database { page_id, view_id } => {
                let word = shown::database(*view_id);
                self.add(&page_link(*page_id, Some(&word), self.book));
            }
            BlockContent::LinkPreview { text } | BlockContent::Embed { text } => {
                match OneLink::shown(&block.content) {
                    Some((shown, link)) => {
                        let line = titled(&link, shown::word(shown), self.book, &mut self.lost);
                        self.add(&line);
                    }
                    None => self.paragraph(text),
                }
            }
            BlockContent::Table { rows } => self.table(rows)?,
            BlockContent::Unsupported { text, .. } => self.unknown(text),
        }
        self.check()
    }

    fn check(&self) -> Result<(), RenderError> {
        match self.out.len() > self.max {
            true => Err(RenderError::TooLong { max: self.max }),
            false => Ok(()),
        }
    }

    /// Ends every open block that a block with this indent is not inside of.
    fn close_hosts(&mut self, indent: u8) {
        while let Some(host) = self.hosts.pop_if(|host| host.indent >= indent) {
            self.prefix.truncate(host.outside);
            if host.is_toggle {
                let next = std::mem::replace(&mut self.current, host.block);
                self.add("</details>");
                self.current = next;
            }
        }
    }

    /// A block of its own. Every line but the first gets the prefix here.
    fn add(&mut self, text: &str) {
        self.begin(false);
        self.push(text);
    }

    /// Begins a line for the next block, right below the last one or with an empty line between.
    fn begin(&mut self, is_tight: bool) {
        let before = self.out.len();
        if !self.out.is_empty() {
            if !is_tight {
                self.out.push('\n');
                self.out.push_str(self.prefix.trim_end());
            }
            self.out.push('\n');
        }
        self.starts.push(Start {
            at: self.out.len(),
            before,
            block: self.current,
        });
        self.out.push_str(&self.prefix);
        self.after_item = false;
    }

    fn push(&mut self, text: &str) {
        let mut lines = text.split('\n');
        self.out.push_str(lines.next().unwrap_or_default());
        for line in lines {
            self.next_line(line);
        }
    }

    fn next_line(&mut self, line: &str) {
        self.out.push('\n');
        if line.is_empty() {
            self.out.push_str(self.prefix.trim_end());
        } else {
            self.out.push_str(&self.prefix);
            self.out.push_str(line);
        }
    }

    fn lines<L: AsRef<str>>(
        &mut self,
        lines: impl IntoIterator<Item = L>,
    ) -> Result<(), RenderError> {
        for line in lines {
            self.next_line(line.as_ref());
            self.check()?;
        }
        Ok(())
    }

    fn host(&mut self, indent: u8, shape: &Shape, text: &[Inline], empty: &str) {
        let mut line = line(text, Place::Paragraph, self.book, &mut self.lost);
        let is_empty = line.is_empty();
        if is_empty {
            line.push_str(empty);
        }
        self.begin(shape.is_tight && self.after_item);
        self.hosts.push(Host {
            indent,
            block: self.current,
            outside: self.prefix.len(),
            is_toggle: false,
        });
        self.prefix.push_str(&shape.inside);
        let line = format!("{}{line}", shape.marker);
        self.push(line.trim_end_matches(' '));
        self.after_item = shape.is_item && !is_empty;
    }

    /// The number of a list item, and where it is in the list that it is in in Markdown. Blocks on
    /// different levels can be on the same one there.
    fn shown_number(&mut self, block: &Block) -> Option<ListNumber> {
        let number = self.numbers.next(block.indent, &block.content);
        let level = u8::try_from(self.hosts.len()).ok();
        let level = level.and_then(|level| Indent::try_from(level).ok());
        let level = level.unwrap_or(Indent::MAX);
        let shown = number.map(|item| BlockContent::Numbered {
            start: Some(item.number),
            text: Vec::new(),
        });
        let shown = shown.as_ref().unwrap_or(&block.content);
        self.shown_numbers.next(level, shown)
    }

    fn numbered(&mut self, item: ListNumber) -> Shape {
        let level = self.hosts.len();
        if self.parentheses.len() <= level {
            self.parentheses.resize(level + 1, false);
        }
        let mut delimiter = '.';
        if let Some(parenthesis) = self.parentheses.get_mut(level) {
            *parenthesis = match item.place {
                ListPlace::First => false,
                ListPlace::Restart => !*parenthesis,
                ListPlace::Next => *parenthesis,
            };
            if *parenthesis {
                delimiter = ')';
            }
        }
        // Of all others the number means nothing to a reader of Markdown.
        if item.number > MAX_NUMBER && item.place != ListPlace::Next {
            self.lost.insert(MarkdownLoss::ListNumber);
        }
        let marker = format!("{}{delimiter} ", item.number.min(MAX_NUMBER));
        Shape {
            // Below the text of another item, only a 1 begins a list.
            is_tight: match item.place {
                ListPlace::First => item.number == 1,
                ListPlace::Restart => false,
                ListPlace::Next => true,
            },
            ..Shape::item(&marker, marker.len())
        }
    }

    fn paragraph(&mut self, text: &[Inline]) {
        let mut line = line(text, Place::Paragraph, self.book, &mut self.lost);
        if line.is_empty() {
            line.push_str(EMPTY);
        } else if is_lone_link(text) {
            line.push_str(SEPARATOR);
        }
        self.add(&line);
    }

    fn heading(&mut self, level: HeadingLevel, text: &[Inline]) {
        let marker = "#".repeat(usize::from(level.number()));
        let line = line(text, Place::OneLine, self.book, &mut self.lost);
        self.add(format!("{marker} {line}").trim_end());
    }

    fn toggle(&mut self, indent: u8, text: &[Inline]) {
        let line = line(text, Place::OneLine, self.book, &mut self.lost);
        self.add(&toggle::first_line(&line));
        self.hosts.push(Host {
            indent,
            block: self.current,
            outside: self.prefix.len(),
            is_toggle: true,
        });
    }

    fn alert(&mut self, color: BlockColor) -> &'static str {
        match color {
            BlockColor::Grey => {
                self.lost.insert(MarkdownLoss::Color);
                "NOTE"
            }
            BlockColor::Blue => "NOTE",
            BlockColor::Green => "TIP",
            BlockColor::Violet => "IMPORTANT",
            BlockColor::Amber => "WARNING",
            BlockColor::Rose => "CAUTION",
        }
    }

    fn code(&mut self, info: &str, text: &str) -> Result<(), RenderError> {
        let fence = "`".repeat(longest_run(text).max(2) + 1);
        self.add(&format!("{fence}{info}"));
        if !text.is_empty() {
            self.lines(text.split('\n'))?;
        }
        self.lines([fence])
    }

    fn table(&mut self, rows: &[TableRow]) -> Result<(), RenderError> {
        let lines = table(rows, self.book, &mut self.lost, &mut self.fillers);
        let lines = lines.ok_or(RenderError::TooManyFillers { max: MAX_FILLERS })?;
        let Some((first, rest)) = lines.split_first() else {
            return Ok(());
        };
        self.add(first);
        self.lines(rest)
    }

    fn unknown(&mut self, text: &str) {
        self.lost.insert(MarkdownLoss::UnknownBlock);
        let mut line = Line::default();
        line.push_text(text, &[]);
        self.paragraph(&line.finish());
    }
}

/// Whether the children of a block are inside of it in Markdown too.
pub(super) fn can_have_children(content: &BlockContent) -> bool {
    // A line that shows its link as something else is a paragraph in Markdown.
    let alone = [
        TextKind::Paragraph,
        TextKind::Heading,
        TextKind::LinkPreview,
        TextKind::Embed,
    ];
    let kind = content.as_line().map(|(kind, _)| kind);
    kind.is_some_and(|kind| !alone.contains(&kind))
}

/// Whether a paragraph would be read as a block for a file or a page.
fn is_lone_link(text: &[Inline]) -> bool {
    let file = |inline: &Inline| match inline {
        Inline::Text { marks, .. } => marks.iter().find_map(|mark| match mark {
            Mark::Link { href } => match href.target() {
                LinkTarget::File(id) => Some(id),
                LinkTarget::Page(_) | LinkTarget::Web(_) => None,
            },
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math
            | Mark::Color { .. }
            | Mark::Comment { .. } => None,
        }),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
    };
    match text {
        [Inline::PageLink { .. }] => true,
        [first, rest @ ..] => {
            file(first).is_some() && rest.iter().all(|inline| file(inline) == file(first))
        }
        [] => false,
    }
}

/// A link with this text, which leads nowhere if the file is lost.
pub(super) fn file_link(text: &str, address: Option<&str>) -> String {
    let mut link = String::from("[");
    push_text(&mut link, text, Position::INSIDE);
    link.push_str("](");
    push_address(&mut link, address.unwrap_or_default());
    link.push(')');
    link
}
