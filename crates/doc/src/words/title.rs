//! The title of a page at the top of its new text.

use zettel_api::{Block, BlockContent, Inline, Mark, PageTitle};

/// The blocks of a new page without the heading that they begin with, if it is the title to the letter: programs
/// like to write the title there too, and a page shows it above its text already. One that is only like the title
/// stays, as what is different in it would be gone.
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
    let is_title = |words: &str| !words.is_empty() && words == title.as_str().trim();
    words.is_some_and(|words| is_title(words.trim()))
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
        | Mark::Math
        | Mark::Color { .. } => false,
    };
    match inline {
        Inline::Text { text, marks } => (!marks.iter().any(is_more)).then_some(text),
        Inline::LineBreak => Some("\n"),
        Inline::Mention { .. } | Inline::PageLink { .. } => None,
    }
}
