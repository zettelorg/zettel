//! The parts of a page's text.

use super::token::groups;

/// The most text of one page that is searched, in bytes: about four thousand pages of a book. Whoever stores
/// the text for search has to keep a little more than this, or nobody notices that a page was cut.
pub const SEARCHED_TEXT: usize = 8 << 20;

/// A part of a page body, in reading order. A phrase can begin in one text and end in the next, as in the lines of a poem or
/// of a list, and in no other two blocks: see [`BlockKind::goes_on`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block<'a> {
    pub kind: BlockKind,
    pub text: &'a str,
}

impl Block<'_> {
    /// Whether there is anything in it that a page can be found by. One of punctuation alone has nothing.
    pub(super) fn has_words(&self) -> bool {
        groups(self.text).next().is_some()
    }
}

impl BlockKind {
    /// Whether a phrase may go on from a block of the kind `before` into the next one, of this kind. Somebody who copies two
    /// lines and looks for them in quotes does not know that they are two blocks. A heading, a tag and a comment are
    /// something of their own.
    #[must_use]
    pub const fn goes_on(self, before: Self) -> bool {
        matches!((before, self), (Self::Text, Self::Text))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Heading,
    Text,
    /// The name of a tag of the page.
    Tag,
    /// Something that somebody said about the page.
    Comment,
}
