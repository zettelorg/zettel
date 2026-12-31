//! From Markdown to blocks.

use std::collections::HashSet;
use std::ops::Range;

use pulldown_cmark::{
    Alignment, BlockQuoteKind, CodeBlockKind, Event, HeadingLevel as Level, Options, Parser, Tag,
    TagEnd,
};
use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, CellSpan, HeadingLevel, ImageAlign, Indent, Inline,
    MarkdownLoss, TableCell, TableRow, TodoState, WIRE_LIMITS,
};

use super::fence::Fence;
use super::inline::{Alone, Piece, ReadLine, State, is_break, read_line, take_icon};
use super::{Losses, Names, OtherWords, Reading, SEPARATOR, parse_as, shown, toggle};
use crate::blocks::{ListNumbers, clean, lines_mut};

/// The most blocks in one text, which are all that a page may have. Table cells count too.
pub(super) const MAX_BLOCKS: usize = WIRE_LIMITS.page_blocks;

/// Markdown as blocks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    /// None of them has an id.
    pub blocks: Vec<Block>,
    pub lost: Losses,
    /// In a comment, the first link whose words can be an older name or the author's. They are among the blocks as the
    /// author's. The text of a page has none.
    pub unclear: Option<OtherWords>,
}

/// Why Markdown was not read. There is no other reason: any text is valid Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ParseError {
    #[error("the Markdown has {bytes} bytes, {max} are allowed")]
    TooLong { bytes: usize, max: usize },
    #[error("the Markdown has more than {max} blocks and table cells")]
    TooManyBlocks { max: usize },
}

/// Reads Markdown.
///
/// No text in it is left out. The text of a link to a page or a person is left to them if it is what
/// `names` has for it, and is the author's otherwise. HTML that is not one of the few pieces described in the
/// [module's documentation](super) stays as text.
///
/// # Errors
///
/// When it is longer than 8 MiB or has more than 20,000 blocks.
pub fn parse(markdown: &str, names: &Names) -> Result<Parsed, ParseError> {
    parse_as(markdown, names, &Reading::Page)
}

pub(super) fn check_length(markdown: &str) -> Result<(), ParseError> {
    let (bytes, max) = (markdown.len(), WIRE_LIMITS.body_request_bytes);
    match bytes > max {
        true => Err(ParseError::TooLong { bytes, max }),
        false => Ok(()),
    }
}

/// Reads Markdown that was made here. It can be longer than what others may send.
pub(super) fn parse_within<'a>(
    markdown: &'a str,
    (names, reading): (&'a Names, &'a Reading),
    max_blocks: usize,
) -> Result<Parsed, ParseError> {
    let parser = parser(markdown);
    let definitions = parser.reference_definitions().iter();
    let mut builder = Builder {
        markdown,
        max_blocks,
        definitions: definitions.map(|(name, _)| name.to_lowercase()).collect(),
        blocks: Vec::new(),
        cells: 0,
        state: State::new(names, reading),
        numbers: ListNumbers::default(),
        containers: Vec::new(),
        level: 0,
        waiting: None,
        line: None,
        code: None,
        html: String::new(),
        rows: Vec::new(),
        cell_end: 0,
    };
    for (event, source) in parser.into_offset_iter() {
        builder.event(event, source)?;
    }
    builder.end_line()?;
    if !builder.definitions.is_empty() {
        builder.state.lost.insert(MarkdownLoss::LinkDefinition);
    }
    Ok(Parsed {
        blocks: builder.blocks,
        lost: builder.state.lost,
        unclear: builder.state.unclear,
    })
}

pub(super) fn parser(markdown: &str) -> Parser<'_> {
    let options = Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_GFM;
    Parser::new_ext(markdown, options)
}

/// What is open around the next block.
enum Container {
    /// A block whose children come next.
    Host { is_toggle: bool },
    /// A list and the number of its next item, if it has numbers.
    List { next: Option<u32> },
}

/// What a line of text becomes.
#[derive(Clone, Copy)]
enum Destination {
    /// A paragraph, or what the line stands for.
    Paragraph,
    /// The text of a block that is there already, by its index.
    Host(usize),
    Heading(HeadingLevel),
    Cell,
}

struct Builder<'a> {
    markdown: &'a str,
    max_blocks: usize,
    blocks: Vec<Block>,
    cells: usize,
    state: State<'a>,
    /// The names of addresses that no link has used yet.
    definitions: HashSet<String>,
    numbers: ListNumbers,
    containers: Vec<Container>,
    /// How many of them are hosts.
    level: usize,
    /// The last host, as long as its text can still come.
    waiting: Option<usize>,
    line: Option<(Destination, Vec<Piece<'a>>)>,
    /// The language and the text of the open code block.
    code: Option<(Fence, String)>,
    html: String,
    rows: Vec<TableRow>,
    /// Where in the Markdown the last table cell ended.
    cell_end: usize,
}

impl<'a> Builder<'a> {
    fn event(&mut self, event: Event<'a>, source: Range<usize>) -> Result<(), ParseError> {
        if let Event::Start(Tag::Link { id, .. } | Tag::Image { id, .. }) = &event
            && !id.is_empty()
        {
            self.definitions.remove(&id.to_lowercase());
        }
        match Piece::of(event) {
            Ok(piece) => self.piece(piece),
            Err(Event::Start(tag)) => return self.start(tag),
            Err(Event::End(tag)) => return self.end(tag, source),
            Err(Event::Html(html)) => self.html.push_str(&html),
            Err(Event::Rule) => {
                self.begin_block()?;
                self.add(BlockContent::Divider)?;
            }
            Err(Event::TaskListMarker(is_done)) => self.make_todo(is_done),
            Err(
                Event::Text(_)
                | Event::Code(_)
                | Event::InlineHtml(_)
                | Event::InlineMath(_)
                | Event::DisplayMath(_)
                | Event::FootnoteReference(_)
                | Event::SoftBreak
                | Event::HardBreak,
            ) => {}
        }
        Ok(())
    }

    fn piece(&mut self, piece: Piece<'a>) {
        if let (Some((_, code)), Piece::Text(text)) = (&mut self.code, &piece) {
            code.push_str(text);
            return;
        }
        // The text of an item comes without a paragraph around it if the list is tight.
        let (_, pieces) = self.line.get_or_insert_with(|| {
            let destination = self
                .waiting
                .map_or(Destination::Paragraph, Destination::Host);
            (destination, Vec::new())
        });
        pieces.push(piece);
    }

    fn start(&mut self, tag: Tag<'a>) -> Result<(), ParseError> {
        match tag {
            Tag::Paragraph => self.end_line()?,
            Tag::Heading { level, .. } => {
                self.begin_block()?;
                let level = self.heading_level(level);
                self.line = Some((Destination::Heading(level), Vec::new()));
            }
            Tag::BlockQuote(kind) => {
                self.begin_block()?;
                self.open(quote(kind))?;
            }
            Tag::CodeBlock(kind) => {
                self.begin_block()?;
                self.code = Some((self.fence(&kind), String::new()));
            }
            Tag::HtmlBlock => self.end_line()?,
            Tag::List(first) => {
                self.end_line()?;
                let next = first.map(|first| u32::try_from(first).unwrap_or(u32::MAX));
                self.containers.push(Container::List { next });
            }
            Tag::Item => self.item()?,
            Tag::Table(alignments) => {
                self.begin_block()?;
                if alignments.iter().any(|side| *side != Alignment::None) {
                    self.state.lost.insert(MarkdownLoss::TableAlignment);
                }
            }
            Tag::TableHead | Tag::TableRow => self.rows.push(TableRow { cells: Vec::new() }),
            Tag::TableCell => self.line = Some((Destination::Cell, Vec::new())),
            // Inside a line, or switched off.
            Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
            | Tag::FootnoteDefinition(_)
            | Tag::DefinitionList
            | Tag::DefinitionListTitle
            | Tag::DefinitionListDefinition
            | Tag::MetadataBlock(_) => {}
        }
        Ok(())
    }

    fn end(&mut self, tag: TagEnd, source: Range<usize>) -> Result<(), ParseError> {
        match tag {
            TagEnd::Paragraph | TagEnd::Heading(_) => self.end_line()?,
            TagEnd::TableCell => {
                self.end_line()?;
                self.cell_end = source.end;
            }
            TagEnd::TableHead | TagEnd::TableRow => {
                let rest = self.markdown.get(self.cell_end..source.end);
                self.further_cells(rest.unwrap_or_default())?;
            }
            TagEnd::BlockQuote(_) | TagEnd::Item => {
                self.end_line()?;
                self.close();
            }
            TagEnd::List(_) => {
                self.containers.pop();
            }
            TagEnd::CodeBlock => {
                if let Some((fence, text)) = self.code.take() {
                    let text = clean(&text);
                    // Its last line has an end, too.
                    let text = text.strip_suffix('\n').unwrap_or(&text).to_owned();
                    self.add(fence.around(text))?;
                }
            }
            TagEnd::HtmlBlock => {
                let html = std::mem::take(&mut self.html);
                self.html_block(&html)?;
            }
            TagEnd::Table => {
                let rows = std::mem::take(&mut self.rows);
                self.add(BlockContent::Table { rows })?;
            }
            TagEnd::Emphasis
            | TagEnd::Strong
            | TagEnd::Strikethrough
            | TagEnd::Superscript
            | TagEnd::Subscript
            | TagEnd::Link
            | TagEnd::Image
            | TagEnd::FootnoteDefinition
            | TagEnd::DefinitionList
            | TagEnd::DefinitionListTitle
            | TagEnd::DefinitionListDefinition
            | TagEnd::MetadataBlock(_) => {}
        }
        Ok(())
    }

    /// Ends the line before a block that is not a part of it. The last host has no text of its own
    /// then, if it did not come yet.
    fn begin_block(&mut self) -> Result<(), ParseError> {
        self.end_line()?;
        self.waiting = None;
        Ok(())
    }

    /// Adds a block at the current level and returns its index.
    fn add(&mut self, content: BlockContent) -> Result<usize, ParseError> {
        let index = self.blocks.len();
        if index + self.cells >= self.max_blocks {
            return Err(self.too_many_blocks());
        }
        let indent = self.indent();
        if usize::from(indent.get()) < self.level {
            self.state.lost.insert(MarkdownLoss::Nesting);
        }
        self.numbers.next(indent, &content);
        self.blocks.push(Block {
            indent,
            ..Block::new(content)
        });
        Ok(index)
    }

    fn too_many_blocks(&self) -> ParseError {
        ParseError::TooManyBlocks {
            max: self.max_blocks,
        }
    }

    fn indent(&self) -> Indent {
        let level = u8::try_from(self.level).ok();
        let level = level.and_then(|level| Indent::try_from(level).ok());
        level.unwrap_or(Indent::MAX)
    }

    /// Adds a block and puts what comes next inside.
    fn open(&mut self, content: BlockContent) -> Result<(), ParseError> {
        let is_toggle = matches!(content, BlockContent::Toggle { .. });
        let block = self.add(content)?;
        self.containers.push(Container::Host { is_toggle });
        self.level += 1;
        self.waiting = (!is_toggle).then_some(block);
        Ok(())
    }

    /// Ends the innermost quote or item, and the toggles in it that have no end.
    fn close(&mut self) {
        self.waiting = None;
        while let Some(container) = self.containers.pop() {
            let Container::Host { is_toggle } = container else {
                continue;
            };
            self.level -= 1;
            if !is_toggle {
                return;
            }
        }
    }

    fn item(&mut self) -> Result<(), ParseError> {
        self.begin_block()?;
        let expected = self.numbers.expected(self.indent());
        let text = Vec::new();
        let item = match self.containers.last_mut() {
            Some(Container::List { next: Some(next) }) => {
                let number = *next;
                *next = number.saturating_add(1);
                let start = (number != expected).then_some(number);
                BlockContent::Numbered { start, text }
            }
            Some(Container::List { next: None } | Container::Host { .. }) | None => {
                BlockContent::Bulleted { text }
            }
        };
        self.open(item)
    }

    /// The marker comes before all text of an item.
    fn make_todo(&mut self, is_done: bool) {
        let Some(block) = self.waiting.and_then(|block| self.blocks.get_mut(block)) else {
            return;
        };
        if matches!(block.content, BlockContent::Numbered { .. }) {
            self.state.lost.insert(MarkdownLoss::ListNumber);
        }
        block.content = BlockContent::Todo {
            state: match is_done {
                true => TodoState::Done,
                false => TodoState::Open,
            },
            text: Vec::new(),
        };
        self.numbers.next(block.indent, &block.content);
    }

    fn end_line(&mut self) -> Result<(), ParseError> {
        let Some((destination, mut pieces)) = self.line.take() else {
            return Ok(());
        };
        match destination {
            Destination::Paragraph => {
                let ReadLine { text, alone, shows } = read_line(pieces, &mut self.state);
                let content = match alone {
                    Some(alone) => block_of(alone),
                    None => shown::paragraph(text, shows, &mut self.state.lost),
                };
                self.add(content)?;
            }
            Destination::Host(host) => {
                self.waiting = None;
                self.set_icon(host, &mut pieces);
                let ReadLine { text, alone, shows } = read_line(pieces, &mut self.state);
                // There are no pictures within text, but there is a place for them right below.
                if let Some(image @ Alone::Image { .. }) = alone {
                    self.add(block_of(image))?;
                    return Ok(());
                }
                self.state
                    .lost
                    .extend(shows.map(|_| MarkdownLoss::LinkTitle));
                let content = self.blocks.get_mut(host).map(|block| &mut block.content);
                let line = content.and_then(|content| lines_mut(content).into_iter().next());
                if let Some(line) = line {
                    *line = text;
                }
            }
            Destination::Heading(level) => {
                let text = self.read_text(pieces);
                self.add(BlockContent::Heading { level, text })?;
            }
            Destination::Cell => {
                let text = self.read_text(pieces);
                self.add_cell(text)?;
            }
        }
        Ok(())
    }

    /// A line that is text whatever it consists of.
    fn read_text(&mut self, pieces: Vec<Piece<'_>>) -> Vec<Inline> {
        let ReadLine { text, alone, shows } = read_line(pieces, &mut self.state);
        if matches!(alone, Some(Alone::Image { .. })) {
            self.state.lost.insert(MarkdownLoss::Image);
        }
        self.state
            .lost
            .extend(shows.map(|_| MarkdownLoss::LinkTitle));
        text
    }

    fn set_icon(&mut self, host: usize, pieces: &mut Vec<Piece<'a>>) {
        if let Some(block) = self.blocks.get_mut(host)
            && let BlockContent::Callout { icon, .. } = &mut block.content
        {
            *icon = take_icon(pieces);
        }
    }

    fn add_cell(&mut self, text: Vec<Inline>) -> Result<(), ParseError> {
        self.cells += 1;
        if self.blocks.len() + self.cells > self.max_blocks {
            return Err(self.too_many_blocks());
        }
        let kind = match self.rows.len() {
            1 => CellKind::Header,
            _ => CellKind::Data,
        };
        if let Some(row) = self.rows.last_mut() {
            row.cells.push(TableCell {
                kind,
                columns: CellSpan::MIN,
                rows: CellSpan::MIN,
                text,
            });
        }
        Ok(())
    }

    /// The cells of a row past the number of columns, which the parser leaves out as GitHub does.
    fn further_cells(&mut self, row: &str) -> Result<(), ParseError> {
        let row = row.trim().trim_start_matches('|').trim_end();
        if row.is_empty() {
            return Ok(());
        }
        // The one form of `\|` in a table, even in code, that is not the end of a cell.
        let row = row.strip_suffix('|').unwrap_or(row).replace("\\|", "\0");
        for cell in row.split('|') {
            let cell = cell.replace('\0', "|");
            let text = self.read_text(one_line(cell.trim()));
            self.add_cell(text)?;
        }
        Ok(())
    }

    /// Finds the ends of toggles in a block of HTML. Everything else in it is text.
    fn html_block(&mut self, html: &str) -> Result<(), ParseError> {
        let mut rest = html;
        let mut text = String::new();
        while !rest.is_empty() {
            if let Some((summary, after)) = toggle::begin(rest) {
                self.html_text(&mut text)?;
                self.begin_block()?;
                let text = self.read_text(one_line(&summary));
                self.open(BlockContent::Toggle { text })?;
                rest = after;
                continue;
            }
            let (line, after) = toggle::split_line(rest);
            let is_toggle =
                |container: &Container| matches!(container, Container::Host { is_toggle: true });
            if line.trim() == toggle::END && self.containers.last().is_some_and(is_toggle) {
                self.html_text(&mut text)?;
                self.begin_block()?;
                self.containers.pop();
                self.level -= 1;
            } else {
                text.push_str(line);
                text.push('\n');
            }
            rest = after;
        }
        self.html_text(&mut text)
    }

    fn html_text(&mut self, text: &mut String) -> Result<(), ParseError> {
        let html = std::mem::take(text);
        let html = html.trim_end();
        if html.is_empty() || html == SEPARATOR {
            return Ok(());
        }
        self.piece(match is_break(html) {
            true => Piece::Html(html.to_owned().into()),
            false => Piece::Text(html.to_owned().into()),
        });
        self.end_line()
    }

    fn heading_level(&mut self, level: Level) -> HeadingLevel {
        match level {
            Level::H1 => HeadingLevel::One,
            Level::H2 => HeadingLevel::Two,
            Level::H3 => HeadingLevel::Three,
            Level::H4 | Level::H5 | Level::H6 => {
                self.state.lost.insert(MarkdownLoss::HeadingLevel);
                HeadingLevel::Three
            }
        }
    }

    fn fence(&mut self, kind: &CodeBlockKind<'_>) -> Fence {
        let info = match kind {
            CodeBlockKind::Fenced(info) => info,
            CodeBlockKind::Indented => "",
        };
        Fence::read(info, &mut self.state.lost)
    }
}

fn quote(kind: Option<BlockQuoteKind>) -> BlockContent {
    let text = Vec::new();
    let color = match kind {
        None => return BlockContent::Quote { text },
        Some(BlockQuoteKind::Note) => BlockColor::Blue,
        Some(BlockQuoteKind::Tip) => BlockColor::Green,
        Some(BlockQuoteKind::Important) => BlockColor::Violet,
        Some(BlockQuoteKind::Warning) => BlockColor::Amber,
        Some(BlockQuoteKind::Caution) => BlockColor::Rose,
    };
    let icon = None;
    BlockContent::Callout { icon, color, text }
}

fn block_of(alone: Alone) -> BlockContent {
    match alone {
        Alone::Image { file_id, alt } => BlockContent::Image {
            file_id,
            alt,
            width: None,
            align: ImageAlign::default(),
        },
        Alone::File { file_id, name } => BlockContent::File { file_id, name },
        Alone::PageLink(page_id) => BlockContent::PageLink { page_id },
    }
}

/// Markdown that can only be a line of text. What would be a block of its own stays as it is.
fn one_line(markdown: &str) -> Vec<Piece<'_>> {
    let mut events = parser(markdown);
    if !matches!(events.next(), Some(Event::Start(Tag::Paragraph))) {
        let text = Some(markdown).filter(|text| !text.trim().is_empty());
        return text
            .map(|text| Piece::Text(text.into()))
            .into_iter()
            .collect();
    }
    events.filter_map(|event| Piece::of(event).ok()).collect()
}
