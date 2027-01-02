//! Blocks in their one form.

use std::collections::HashSet;

use zettel_api::{Block, BlockContent, BlockId, Indent};

use super::line::{canonical_line, clean, single_line};
use super::lines::lines_mut;
use super::one_link::ShownAs;

/// Follows the indents of a page from the top and says how deep each block is shown.
#[derive(Debug, Default)]
pub(super) struct Outline {
    /// The most that the next block can have.
    deepest: u8,
}

impl Outline {
    pub(super) fn shown(&mut self, indent: Indent) -> Indent {
        let shown = Indent::try_from(self.deepest).map_or(indent, |deepest| indent.min(deepest));
        self.deepest = (shown.get() + 1).min(Indent::MAX.get());
        shown
    }
}

/// The blocks in the form that [`read`](super::read()) gives. An id that an earlier block has
/// becomes `None`.
pub(crate) fn canonical(blocks: &[Block]) -> Vec<Block> {
    let mut outline = Outline::default();
    let block = |(block, id): (&Block, Option<&BlockId>)| Block {
        id: id.cloned(),
        indent: outline.shown(block.indent),
        content: canonical_content(&block.content),
    };
    blocks.iter().zip(own_ids(blocks)).map(block).collect()
}

/// The id by which each block is known. A merge can leave an id in a page twice: the first block with it has it,
/// and every other one counts as having none.
pub(super) fn own_ids(blocks: &[Block]) -> impl Iterator<Item = Option<&BlockId>> {
    let mut ids = HashSet::new();
    let ids_of = blocks.iter().map(|block| block.id.as_ref());
    ids_of.map(move |id| id.filter(|id| ids.insert(*id)))
}

fn canonical_content(content: &BlockContent) -> BlockContent {
    let mut content = content.clone();
    for line in lines_mut(&mut content) {
        *line = canonical_line(line);
    }
    match &mut content {
        BlockContent::Code { text, .. } | BlockContent::Html { text, .. } => {
            *text = clean(text).into_owned()
        }
        BlockContent::Image { alt: line, .. } | BlockContent::File { name: line, .. } => {
            *line = single_line(line);
        }
        BlockContent::Unsupported { name, text } => {
            *name = single_line(name);
            *text = clean(text).into_owned();
        }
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
        | BlockContent::PageLink { .. }
        | BlockContent::Database { .. }
        | BlockContent::LinkPreview { .. }
        | BlockContent::Embed { .. }
        | BlockContent::Table { .. } => {}
    }
    // What shows a link as something else has a line that is that link. Any other line is a paragraph.
    if let BlockContent::LinkPreview { text } = content {
        return ShownAs::Preview.around(text);
    }
    if let BlockContent::Embed { text } = content {
        return ShownAs::Embed.around(text);
    }
    content
}
