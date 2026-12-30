//! What Markdown is read as: the text of a page, or a comment.

use std::collections::BTreeSet;

use zettel_api::{Inline, PageId, UserId};

use super::Names;
use super::inline::Alone;
use super::parse::{MAX_BLOCKS, ParseError, Parsed, check_length, parse_within};

/// Whom and what a line names by itself: its mentions, and its links that show the title of a page. A link with words of
/// its author is none of them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NamedThere {
    pages: BTreeSet<PageId>,
    people: BTreeSet<UserId>,
}

impl NamedThere {
    #[must_use]
    pub fn of(line: &[Inline]) -> Self {
        let mut named = Self::default();
        for piece in line {
            match piece {
                Inline::Mention { user_id, .. } => {
                    named.people.insert(*user_id);
                }
                Inline::PageLink { page_id } => {
                    named.pages.insert(*page_id);
                }
                Inline::Text { .. } | Inline::LineBreak => {}
            }
        }
        named
    }
}

/// What a text is read as.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Reading {
    /// The text of a page, where a link that is alone in a paragraph is a block.
    #[default]
    Page,
    /// A comment, where such a link is a piece of a line like any other, with its marks.
    ///
    /// It has what the comment names until now. Whoever sends back a comment that they have read sends the names from
    /// then, and a page or a person may be called something else since. So what the comment names already stays that,
    /// whatever stands in the brackets. Words that are to stand there instead have a `<!-- -->` beside them, as we write
    /// it.
    Remark(NamedThere),
}

impl Reading {
    /// Whether what is alone in a paragraph is a block. In a comment only a picture is: no line can have one, and it is
    /// refused as what it is.
    pub(super) fn has_block(&self, alone: &Alone) -> bool {
        match (self, alone) {
            (Self::Page, _) | (Self::Remark(_), Alone::Image { .. }) => true,
            (Self::Remark(_), Alone::File { .. } | Alone::PageLink(_)) => false,
        }
    }

    /// Whether the text shows the title of this page already.
    pub(super) fn names_page(&self, page: PageId) -> bool {
        match self {
            Self::Page => false,
            Self::Remark(named) => named.pages.contains(&page),
        }
    }

    /// Whether the text mentions this person already.
    pub(super) fn names_person(&self, person: UserId) -> bool {
        match self {
            Self::Page => false,
            Self::Remark(named) => named.people.contains(&person),
        }
    }
}

/// The same as [`parse`](super::parse()), for whatever the text is.
///
/// # Errors
///
/// As for [`parse`](super::parse()).
pub fn parse_as(markdown: &str, names: &Names, reading: &Reading) -> Result<Parsed, ParseError> {
    check_length(markdown)?;
    parse_within(markdown, (names, reading), MAX_BLOCKS)
}
