//! Blocks in their one form.

use std::collections::HashSet;

use zettel_api::{Block, BlockContent, Indent};

use super::line::{canonical_line, clean, single_line};
use super::lines::lines_mut;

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
    let mut ids = HashSet::new();
    let block = |block: &Block| Block {
        id: block.id.clone().filter(|id| ids.insert(id.clone())),
        indent: outline.shown(block.indent),
        content: canonical_content(&block.content),
    };
    blocks.iter().map(block).collect()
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
        | BlockContent::PageLink { .. }
        | BlockContent::Table { .. } => {}
    }
    content
}
