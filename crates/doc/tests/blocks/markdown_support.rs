//! Short ways to write pages down that are compared with Markdown.

use zettel_api::{
    Block, BlockColor, BlockContent, CellKind, CellSpan, DisplayName, HeadingLevel, Inline,
    LongLines, PageTitle, TableCell, TableRow, TodoState,
};
use zettel_doc::markdown::{self, Losses, Names, ParseError, Parsed, render};

use crate::support::{block, page_id, text, user_id, without_ids};

pub(crate) fn names() -> Names {
    let title = PageTitle::try_from("Trip [2026]".to_owned()).unwrap();
    let name = DisplayName::try_from("Ana_B".to_owned()).unwrap();
    Names {
        pages: [(page_id(), title)].into(),
        people: [(user_id(), name)].into(),
    }
}

/// Markdown by somebody who sees the title and the name.
pub(crate) fn parse(markdown: &str) -> Result<Parsed, ParseError> {
    markdown::parse(markdown, &names())
}

/// The blocks and the Markdown are the same thing in both directions.
#[track_caller]
pub(crate) fn assert_both_ways(blocks: &[Block], markdown: &str) {
    let rendered = render(blocks, &names()).unwrap();
    assert_eq!(rendered.markdown, markdown);
    assert_eq!(rendered.lost, Losses::new());
    assert_eq!(read(markdown), without_ids(blocks));
}

/// The blocks of Markdown that loses nothing.
#[track_caller]
pub(crate) fn read(markdown: &str) -> Vec<Block> {
    let Parsed { blocks, lost, .. } = parse(markdown).unwrap();
    assert_eq!(lost, Losses::new());
    blocks
}

/// `(indent, content)` as blocks.
pub(crate) fn page(blocks: Vec<(u8, BlockContent)>) -> Vec<Block> {
    let blocks = blocks.into_iter().enumerate();
    blocks
        .map(|(index, (indent, content))| block(&format!("b{index}"), indent, content))
        .collect()
}

pub(crate) fn one(content: BlockContent) -> Vec<Block> {
    page(vec![(0, content)])
}

pub(crate) fn line(inlines: Vec<Inline>) -> Vec<Block> {
    one(BlockContent::Paragraph { text: inlines })
}

pub(crate) fn heading(level: HeadingLevel, line: &str) -> BlockContent {
    BlockContent::Heading {
        level,
        text: vec![text(line)],
    }
}

pub(crate) fn bulleted(line: &str) -> BlockContent {
    BlockContent::Bulleted {
        text: vec![text(line)],
    }
}

pub(crate) fn numbered(start: Option<u32>, line: &str) -> BlockContent {
    BlockContent::Numbered {
        start,
        text: vec![text(line)],
    }
}

pub(crate) fn todo(state: TodoState, line: &str) -> BlockContent {
    BlockContent::Todo {
        state,
        text: vec![text(line)],
    }
}

pub(crate) fn toggle(line: &str) -> BlockContent {
    BlockContent::Toggle {
        text: vec![text(line)],
    }
}

pub(crate) fn quote(line: &str) -> BlockContent {
    BlockContent::Quote {
        text: vec![text(line)],
    }
}

pub(crate) fn callout(color: BlockColor, icon: Option<&str>, line: &str) -> BlockContent {
    BlockContent::Callout {
        icon: icon.map(|icon| icon.to_owned().try_into().unwrap()),
        color,
        text: vec![text(line)],
    }
}

pub(crate) fn code(language: Option<&str>, text: &str) -> BlockContent {
    BlockContent::Code {
        language: language.map(|name| name.to_owned().try_into().unwrap()),
        long_lines: LongLines::default(),
        text: text.to_owned(),
    }
}

pub(crate) fn cell(kind: CellKind, columns: u8, rows: u8, inlines: Vec<Inline>) -> TableCell {
    TableCell {
        kind,
        columns: CellSpan::try_from(columns).unwrap(),
        rows: CellSpan::try_from(rows).unwrap(),
        text: inlines,
    }
}

/// A table with headers in the first row.
pub(crate) fn table(rows: &[&[&str]]) -> BlockContent {
    let row = |(index, cells): (usize, &&[&str])| {
        let kind = match index {
            0 => CellKind::Header,
            _ => CellKind::Data,
        };
        let cells = cells.iter().map(|line| match *line {
            "" => cell(kind, 1, 1, Vec::new()),
            line => cell(kind, 1, 1, vec![text(line)]),
        });
        TableRow {
            cells: cells.collect(),
        }
    };
    BlockContent::Table {
        rows: rows.iter().enumerate().map(row).collect(),
    }
}
