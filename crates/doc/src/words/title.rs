//! The title of a page at the top of its new text.

use zettel_api::{Block, BlockContent, Inline, Mark, PageTitle};

use super::fold::is_same;

/// The blocks of a new page without the heading that they begin with, if it says the same as the title: programs
/// like to write the title there too, and a page shows it above its text already.
///
/// A heading that has more than text stays, such as one with a link: that would be lost with it. So does a heading
/// further down.
#[must_use]
pub fn without_title(mut blocks: Vec<Block>, title: &PageTitle) -> Vec<Block> {
    if blocks.first().is_some_and(|block| only_says(block, title)) {
        blocks.remove(0);
    }
    blocks
}

fn only_says(block: &Block, title: &PageTitle) -> bool {
    let BlockContent::Heading { text, .. } = &block.content else {
        return false;
    };
    let words: Option<String> = text.iter().map(plain).collect();
    words.is_some_and(|words| is_same(&words, title.as_str()))
}

/// Text that is nothing else, however it looks.
fn plain(inline: &Inline) -> Option<&str> {
    let is_more = |mark: &Mark| match mark {
        Mark::Link { .. } | Mark::Comment { .. } => true,
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Color { .. } => false,
    };
    match inline {
        Inline::Text { text, marks } => (!marks.iter().any(is_more)).then_some(text),
        Inline::LineBreak => Some("\n"),
        Inline::Mention { .. } | Inline::PageLink { .. } => None,
    }
}
