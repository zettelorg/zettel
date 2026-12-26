//! The parts of a page's text.

/// The most text of one page that is searched, in bytes: about four thousand pages of a book. Whoever stores
/// the text for search has to keep a little more than this, or nobody notices that a page was cut.
pub const SEARCHED_TEXT: usize = 8 << 20;

/// A part of a page body, in reading order. Phrases do not match across blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block<'a> {
    pub kind: BlockKind,
    pub text: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    Heading,
    Text,
}
