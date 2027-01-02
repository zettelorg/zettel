//! A line that is one link to another site, which a block can show as something else than its text.

use zettel_api::{BlockContent, Inline, LinkHref, Mark, TextKind, WebLink};

/// As what a block shows the one link of its line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShownAs {
    /// As a card with what the other site says about itself.
    Preview,
    /// As the other site's own player or map, in a frame.
    Embed,
}

impl ShownAs {
    pub const ALL: [Self; 2] = [Self::Preview, Self::Embed];

    /// The block that shows `line` so. A line that is more than one link, or less, stays a paragraph: there is
    /// no other way to such a block, so none has an address that its text does not have.
    #[must_use]
    pub fn around(self, line: Vec<Inline>) -> BlockContent {
        if OneLink::of(&line).is_none() {
            return BlockContent::Paragraph { text: line };
        }
        match self {
            Self::Preview => BlockContent::LinkPreview { text: line },
            Self::Embed => BlockContent::Embed { text: line },
        }
    }

    /// The kind of line that says so in the document.
    #[must_use]
    pub const fn kind(self) -> TextKind {
        match self {
            Self::Preview => TextKind::LinkPreview,
            Self::Embed => TextKind::Embed,
        }
    }

    pub(super) const fn of_kind(kind: TextKind) -> Option<Self> {
        match kind {
            TextKind::LinkPreview => Some(Self::Preview),
            TextKind::Embed => Some(Self::Embed),
            TextKind::Paragraph
            | TextKind::Heading
            | TextKind::Bulleted
            | TextKind::Numbered
            | TextKind::Todo
            | TextKind::Toggle
            | TextKind::Quote
            | TextKind::Callout => None,
        }
    }
}

/// A line that is one link to another site and nothing else: there is text, and every letter of it is under
/// that link, but for spaces beside it, which a person leaves there while typing. The words and how they look
/// are the line's own, as in any other line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OneLink<'a> {
    line: &'a [Inline],
    href: WebLink,
}

impl<'a> OneLink<'a> {
    #[must_use]
    pub fn of(line: &'a [Inline]) -> Option<Self> {
        let mut links = line.iter().filter_map(|inline| match inline {
            Inline::Text { text, marks } => match link_under(marks) {
                None if text.chars().all(|letter| letter == ' ') => None,
                link => Some(link),
            },
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => Some(None),
        });
        let first = links.next()??;
        let href = links
            .all(|link| link == Some(first))
            .then(|| first.web())??;
        Some(Self { line, href })
    }

    /// The link that a block shows as something else, and as what.
    #[must_use]
    pub fn shown(content: &'a BlockContent) -> Option<(ShownAs, Self)> {
        let (kind, line) = content.as_line()?;
        ShownAs::of_kind(kind).zip(Self::of(line))
    }

    /// Where it leads.
    #[must_use]
    pub const fn href(&self) -> &WebLink {
        &self.href
    }

    /// What it says: the whole line.
    #[must_use]
    pub const fn line(&self) -> &'a [Inline] {
        self.line
    }
}

fn link_under(marks: &[Mark]) -> Option<&LinkHref> {
    marks.iter().find_map(|mark| match mark {
        Mark::Link { href } => Some(href),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Math
        | Mark::Color { .. }
        | Mark::Comment { .. } => None,
    })
}
