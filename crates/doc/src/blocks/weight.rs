//! What a page takes in memory, told from its blocks before anything is made of them.
//!
//! It is the weight of the document that they are or become, by the measure of
//! [`weigh_document`](crate::engine::weigh_document): by the things in it, and hardly by its letters. All that is
//! made of a page on the way takes some share of the same number.

use zettel_api::{Block, BlockContent, Inline};

use super::lines::lines;
use crate::engine::PER_THING;

/// The element, its text and its id.
const BLOCK: usize = 3;
/// What says more about a block: its indent, its kind, a color.
const ATTRIBUTES: usize = 2;
/// The element, its text, and one attribute.
const CELL: usize = 3;
/// An element between two pieces of text, with its id and whom or what it names.
const NAMING: usize = 3;
/// Where it begins, and where it ends.
const MARK: usize = 2;
/// With the bytes that are written down for it.
const EACH: usize = PER_THING + 40;

/// The memory that a document with these blocks takes. Rather too much than too little.
#[must_use]
pub fn weigh(blocks: &[Block]) -> usize {
    blocks.iter().map(of_block).sum()
}

fn of_block(block: &Block) -> usize {
    let mut things = BLOCK;
    if block.indent.get() > 0 {
        things += 1;
    }
    let mut letters = 0;
    match &block.content {
        BlockContent::Table { rows } => {
            things += rows
                .iter()
                .map(|row| 2 + CELL * row.cells.len())
                .sum::<usize>();
        }
        BlockContent::Code { text, .. }
        | BlockContent::Html { text, .. }
        | BlockContent::Unsupported { text, .. }
        | BlockContent::Image { alt: text, .. }
        | BlockContent::File { name: text, .. } => {
            things += ATTRIBUTES;
            letters += text.len();
        }
        // Its kind, and the line that is the link: written out, and in the mark over that.
        BlockContent::LinkPreview { href } | BlockContent::Embed { href } => {
            things += ATTRIBUTES + 1 + MARK;
            letters += 2 * href.as_str().len();
        }
        BlockContent::Paragraph { .. } | BlockContent::Divider => {}
        BlockContent::Heading { .. }
        | BlockContent::Bulleted { .. }
        | BlockContent::Numbered { .. }
        | BlockContent::Todo { .. }
        | BlockContent::Toggle { .. }
        | BlockContent::Quote { .. }
        | BlockContent::Callout { .. }
        | BlockContent::PageLink { .. } => things += ATTRIBUTES,
    }
    for inline in lines(&block.content).into_iter().flatten() {
        match inline {
            Inline::Text { text, marks } => {
                things += 1 + MARK * marks.len();
                letters += text.len();
            }
            Inline::LineBreak => things += 1,
            Inline::Mention { .. } | Inline::PageLink { .. } => things += NAMING,
        }
    }
    things * EACH + letters
}

/// The same for blocks as JSON, which is quicker than reading them. Every inline and every mark says what `type`
/// it is, and so does the `content` of a block.
#[must_use]
pub fn weigh_json(blocks: &str) -> usize {
    let count = |key: &str| blocks.matches(key).count();
    // In the database there is a space after each colon.
    let things =
        count("\"type\":") * MARK + count("\"content\":") * ATTRIBUTES + count("\"kind\":") * CELL;
    things * EACH + blocks.len()
}
