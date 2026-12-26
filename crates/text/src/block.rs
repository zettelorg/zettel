//! The parts of a page's text.

/// A part of a page body, in reading order. Phrases do not match across blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block<'a> {
    pub kind: BlockKind,
    pub text: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// Weight B.
    Heading,
    /// Weight D.
    Text,
}
