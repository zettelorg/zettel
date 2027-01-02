//! How long the text of a page is, for a person.

use zettel_api::{Block, BlockContent, Inline};

use super::lines::lines;

/// How many letters somebody has written on a page. Titles of pages and names of people do not count: they
/// are not a part of the text.
#[must_use]
pub fn count_letters(blocks: &[Block]) -> usize {
    let letters = blocks.iter().map(|block| letters(&block.content).count());
    letters.sum()
}

/// What somebody has written in a block: its lines, code, the description of a picture, the name of a file.
fn letters(content: &BlockContent) -> impl Iterator<Item = char> {
    let own = match content {
        BlockContent::Code { text, .. }
        | BlockContent::Html { text, .. }
        | BlockContent::Unsupported { text, .. }
        | BlockContent::Image { alt: text, .. }
        | BlockContent::File { name: text, .. } => text.as_str(),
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
        | BlockContent::Table { .. }
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. } => "",
    };
    let of_lines = lines(content)
        .into_iter()
        .flatten()
        .map(|inline| match inline {
            Inline::Text { text, .. } => text.as_str(),
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => "",
        });
    let texts = of_lines.chain(std::iter::once(own));
    texts.flat_map(str::chars)
}
