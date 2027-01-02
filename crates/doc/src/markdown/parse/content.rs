//! What the parser finds, as the content of a block.

use pulldown_cmark::BlockQuoteKind;
use zettel_api::{BlockColor, BlockContent, ImageAlign};

use super::super::inline::Alone;

/// A quote, or one of GitHub's alerts.
pub(super) fn quote(kind: Option<BlockQuoteKind>) -> BlockContent {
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

/// What stands alone in a paragraph is a block.
pub(super) fn block_of(alone: Alone) -> BlockContent {
    match alone {
        Alone::Image {
            file_id,
            alt,
            width,
        } => BlockContent::Image {
            file_id,
            alt,
            width,
            align: ImageAlign::default(),
        },
        Alone::File { file_id, name } => BlockContent::File { file_id, name },
        Alone::PageLink(page_id) => BlockContent::PageLink { page_id },
        Alone::Database { page_id, view_id } => BlockContent::Database { page_id, view_id },
    }
}
