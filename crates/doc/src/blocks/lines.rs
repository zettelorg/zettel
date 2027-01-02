//! The lines of text inside a block, whatever its kind.

use zettel_api::{BlockContent, Inline};

/// The one of a block of text, or that of each cell of a table.
pub(crate) fn lines(content: &BlockContent) -> Vec<&[Inline]> {
    if let Some((_, text)) = content.as_line() {
        return vec![text];
    }
    match content {
        BlockContent::Table { rows } => {
            let cells = rows.iter().flat_map(|row| &row.cells);
            cells.map(|cell| cell.text.as_slice()).collect()
        }
        BlockContent::Paragraph { .. }
        | BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Code { .. }
        | BlockContent::Html { .. }
        | BlockContent::Divider
        | BlockContent::Contents
        | BlockContent::Image { .. }
        | BlockContent::File { .. }
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. }
        | BlockContent::Unsupported { .. } => Vec::new(),
    }
}

/// Every line of text in a block, a table with one for each cell, to change them.
pub fn lines_mut(content: &mut BlockContent) -> Vec<&mut Vec<Inline>> {
    match content {
        BlockContent::Paragraph { text }
        | BlockContent::Heading { text, .. }
        | BlockContent::Bulleted { text }
        | BlockContent::Numbered { text, .. }
        | BlockContent::Todo { text, .. }
        | BlockContent::Toggle { text }
        | BlockContent::Quote { text }
        | BlockContent::Callout { text, .. }
        | BlockContent::LinkPreview { text }
        | BlockContent::Embed { text } => vec![text],
        BlockContent::Table { rows } => {
            let cells = rows.iter_mut().flat_map(|row| &mut row.cells);
            cells.map(|cell| &mut cell.text).collect()
        }
        BlockContent::Code { .. }
        | BlockContent::Html { .. }
        | BlockContent::Divider
        | BlockContent::Contents
        | BlockContent::Image { .. }
        | BlockContent::File { .. }
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. }
        | BlockContent::Unsupported { .. } => Vec::new(),
    }
}
