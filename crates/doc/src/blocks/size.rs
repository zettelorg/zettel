//! What blocks take while they wait.

use zettel_api::{Block, BlockContent, Inline, Mark, TableCell};

use super::lines::lines;

/// About how many bytes of memory `blocks` take. For whoever keeps them for a while and has a limit.
#[must_use]
pub fn held(blocks: &[Block]) -> usize {
    size_of_val(blocks)
        + blocks
            .iter()
            .map(|it| of_content(&it.content))
            .sum::<usize>()
}

fn of_content(content: &BlockContent) -> usize {
    let inlines = lines(content).into_iter().map(of_line).sum::<usize>();
    let rest = match content {
        BlockContent::Code { text, .. }
        | BlockContent::Html { text, .. }
        | BlockContent::Unsupported { text, .. }
        | BlockContent::Image { alt: text, .. }
        | BlockContent::File { name: text, .. } => text.len(),
        BlockContent::Table { rows } => {
            let cells = rows.iter().map(|row| row.cells.len()).sum::<usize>();
            size_of_val(rows.as_slice()) + cells * size_of::<TableCell>()
        }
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
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. } => 0,
    };
    inlines + rest
}

fn of_line(line: &[Inline]) -> usize {
    let texts = line.iter().map(|inline| match inline {
        Inline::Text { text, marks } => text.len() + marks.iter().map(of_mark).sum::<usize>(),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => 0,
    });
    size_of_val(line) + texts.sum::<usize>()
}

fn of_mark(mark: &Mark) -> usize {
    let text = match mark {
        Mark::Link { href } => href.as_str().len(),
        // The id of a thread is in the mark itself.
        Mark::Comment { .. }
        | Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Math
        | Mark::Color { .. } => 0,
    };
    size_of::<Mark>() + text
}
