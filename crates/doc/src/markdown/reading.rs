//! What Markdown is read as: the text of a page, or a comment.

use std::collections::BTreeSet;

use zettel_api::{Inline, PageId, UserId};

use super::inline::Alone;
use super::parse::{MAX_BLOCKS, ParseError, Parsed, check_length, parse_within};
use super::{Names, SEPARATOR, render_remark};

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
    /// then, and a page or a person may be called something else since. So words in the brackets of such a link that are
    /// not the name of today can be an older one or the author's own, and nobody guesses: they are [`OtherWords`]. A
    /// `<!-- -->` beside them says that they are the author's.
    Remark(NamedThere),
}

impl Reading {
    /// Whether what is alone in a paragraph is a block. In a comment only a picture is: no line can have one, and it is
    /// refused as what it is.
    pub(super) fn has_block(&self, alone: &Alone) -> bool {
        match (self, alone) {
            (Self::Page, _) | (Self::Remark(_), Alone::Image { .. }) => true,
            (Self::Remark(_), Alone::File { .. } | Alone::PageLink(_) | Alone::Database { .. }) => {
                false
            }
        }
    }

    /// Whether the text shows the title of this page already, or mentions this person.
    pub(super) fn names(&self, named: &Inline) -> bool {
        let there = match self {
            Self::Page => return false,
            Self::Remark(there) => there,
        };
        match named {
            Inline::PageLink { page_id } => there.pages.contains(page_id),
            Inline::Mention { user_id, .. } => there.people.contains(user_id),
            Inline::Text { .. } | Inline::LineBreak => false,
        }
    }
}

/// Words in the brackets of a link to a page or a person that a comment names already, which are not what that is called
/// today. They can be its older name or words of the author, and what is right for one of the two is wrong for the other.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "the link that says \"{words}\" leads to something that this comment names already, as `{today}` now. Its words can be \
     an older name or your own: write the link like that, or, if they are your own, put `{mark}` before its `]`",
    mark = SEPARATOR
)]
pub struct OtherWords {
    /// As a person reads them, without the Markdown of the link: they only say which link is meant, and nobody can copy
    /// them back.
    words: String,
    /// The whole link as it is written today.
    today: String,
}

impl OtherWords {
    /// The most characters of the words that are shown.
    const MAX_CHARS: usize = 100;

    /// `named` is the page or the person.
    pub(super) fn new(named: Inline, words: &str, names: &Names) -> Self {
        let mut shown: String = words.chars().take(Self::MAX_CHARS).collect();
        if shown.len() < words.len() {
            shown.push('…');
        }
        Self {
            words: shown,
            today: render_remark(&[named], names),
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
