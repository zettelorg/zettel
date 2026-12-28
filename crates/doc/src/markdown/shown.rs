//! A link that a page shows as something else than its text: what its title says in Markdown.

use zettel_api::{BlockContent, WebLink};

use super::escape::{Position, push_address, push_text};

/// As what a link that is alone in a paragraph is shown, by the word that is its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    Preview,
    Embed,
}

impl Shown {
    const ALL: [Self; 2] = [Self::Preview, Self::Embed];

    /// The title that says so. With any other title, or none, the link is text.
    const fn word(self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Embed => "embed",
        }
    }

    pub(super) fn read(title: &str) -> Option<Self> {
        let title = title.trim();
        Self::ALL
            .into_iter()
            .find(|shown| title.eq_ignore_ascii_case(shown.word()))
    }

    pub(super) fn around(self, href: WebLink) -> BlockContent {
        match self {
            Self::Preview => BlockContent::LinkPreview { href },
            Self::Embed => BlockContent::Embed { href },
        }
    }

    /// The link as Markdown: its address as its text, and the word behind it.
    pub(super) fn link(self, href: &WebLink) -> String {
        let mut link = String::from("[");
        push_text(&mut link, href.as_str(), Position::INSIDE);
        link.push_str("](");
        push_address(&mut link, href.as_str());
        link.push_str(" \"");
        link.push_str(self.word());
        link.push_str("\")");
        link
    }
}
