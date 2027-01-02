//! The one form of blocks, written a second time and more simply, to compare what the crate makes with.

use zettel_api::{Block, BlockContent, Indent, Inline, Mark};

/// The one form of blocks, written a second time and more simply, for blocks without line ends and
/// NUL characters in their text.
pub(crate) fn tidy(blocks: &[Block]) -> Vec<Block> {
    let mut deepest = 0;
    let mut tidy = blocks.to_vec();
    for block in &mut tidy {
        let indent = block.indent.get().min(deepest);
        deepest = indent + 1;
        block.indent = Indent::try_from(indent).unwrap();
        match &mut block.content {
            BlockContent::Paragraph { text }
            | BlockContent::Heading { text, .. }
            | BlockContent::Bulleted { text }
            | BlockContent::Numbered { text, .. }
            | BlockContent::Todo { text, .. }
            | BlockContent::Toggle { text }
            | BlockContent::Quote { text }
            | BlockContent::Callout { text, .. } => tidy_line(text),
            // What shows a link as something else has a line that is the link. Any other is a paragraph.
            BlockContent::LinkPreview { text } | BlockContent::Embed { text } => {
                tidy_line(text);
                if !is_one_link(text) {
                    let text = std::mem::take(text);
                    block.content = BlockContent::Paragraph { text };
                }
            }
            BlockContent::Table { rows } => {
                let cells = rows.iter_mut().flat_map(|row| &mut row.cells);
                cells.for_each(|cell| tidy_line(&mut cell.text));
            }
            BlockContent::Code { .. }
            | BlockContent::Html { .. }
            | BlockContent::Divider
            | BlockContent::Contents
            | BlockContent::Image { .. }
            | BlockContent::File { .. }
            | BlockContent::PageLink { .. }
            | BlockContent::Database { .. }
            | BlockContent::Unsupported { .. } => {}
        }
    }
    tidy
}

/// Whether all the words of a line are under one link to another site, with nothing but spaces beside it.
fn is_one_link(line: &[Inline]) -> bool {
    let mut addresses = Vec::new();
    for inline in line {
        let Inline::Text { text, marks } = inline else {
            return false;
        };
        let links = marks.iter().filter_map(|mark| match mark {
            Mark::Link { href } => Some(href),
            Mark::Bold
            | Mark::Italic
            | Mark::Underline
            | Mark::Strike
            | Mark::Code
            | Mark::Math
            | Mark::Color { .. }
            | Mark::Comment { .. } => None,
        });
        let before = addresses.len();
        addresses.extend(links);
        if addresses.len() == before && text.chars().any(|letter| letter != ' ') {
            return false;
        }
    }
    let is_same = addresses.windows(2).all(|pair| pair[0] == pair[1]);
    is_same && addresses.first().is_some_and(|href| href.web().is_some())
}

fn tidy_line(line: &mut Vec<Inline>) {
    let mut tidy: Vec<Inline> = Vec::new();
    for inline in line.drain(..) {
        let Inline::Text { text, marks } = inline else {
            tidy.push(inline);
            continue;
        };
        if text.is_empty() {
            continue;
        }
        let marks = tidy_marks(&marks);
        if let Some(Inline::Text {
            text: last,
            marks: same,
        }) = tidy.last_mut()
            && *same == marks
        {
            last.push_str(&text);
        } else {
            tidy.push(Inline::Text { text, marks });
        }
    }
    *line = tidy;
}

fn tidy_marks(marks: &[Mark]) -> Vec<Mark> {
    const NO_COLOR: Mark = Mark::Color {
        text: None,
        background: None,
    };
    let mut sorted: Vec<_> = marks.iter().filter(|mark| **mark != NO_COLOR).collect();
    // What is a formula is drawn as one.
    if sorted.contains(&&Mark::Math) {
        sorted.retain(|mark| **mark != Mark::Code);
    }
    sorted.sort();
    let kind = |mark: &Mark| serde_json::to_value(mark).unwrap()["type"].clone();
    let mut tidy: Vec<Mark> = Vec::new();
    for mark in sorted {
        if tidy.iter().all(|other| kind(other) != kind(mark)) {
            tidy.push(mark.clone());
        }
    }
    tidy
}
