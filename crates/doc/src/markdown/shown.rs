//! A link that a page shows as something else than its text: what its title says in Markdown.

use zettel_api::{BlockContent, Inline, MarkdownLoss};

use super::Losses;
use crate::blocks::{OneLink, ShownAs};

/// The title that says as what a link is shown. With any other title, or none, the link is text.
pub(super) const fn word(shown: ShownAs) -> &'static str {
    match shown {
        ShownAs::Preview => "preview",
        ShownAs::Embed => "embed",
    }
}

pub(super) fn read(title: &str) -> Option<ShownAs> {
    let title = title.trim();
    let mut all = ShownAs::ALL.into_iter();
    all.find(|shown| title.eq_ignore_ascii_case(word(*shown)))
}

/// What a paragraph is whose links have such a title: the block that shows its one link so, with the words
/// of the link. Of a paragraph with more in it than one link, the title is lost.
pub(super) fn paragraph(
    text: Vec<Inline>,
    shows: Option<ShownAs>,
    lost: &mut Losses,
) -> BlockContent {
    let Some(shown) = shows else {
        return BlockContent::Paragraph { text };
    };
    if OneLink::of(&text).is_none() {
        lost.insert(MarkdownLoss::LinkTitle);
    }
    shown.around(text)
}
