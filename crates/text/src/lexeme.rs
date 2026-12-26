//! The lexemes words are indexed under.

use super::stem::stem;

/// Marks a stem. No folded word contains it, so a stem never collides with a word as written.
const MARK: char = '~';
/// Marks a part of a name. No folded word contains it either.
const PART_MARK: char = '+';

/// Something a page can contain and a query can ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lexeme {
    /// A folded word, a compound in one word, or a pair of characters.
    Exact(String),
    /// A folded word inside a `camelCase` name. Kept apart from words as written, so that quotes
    /// and exclusions do not see `java` in `JavaScript`.
    Part(String),
    /// The stem of a word that is not its own stem, or of any part.
    Stem(String),
}

impl Lexeme {
    /// What everything but a word as written begins with.
    pub(super) const MARKS: [char; 2] = [MARK, PART_MARK];

    /// The lexeme as the index stores it.
    pub(super) fn stored(&self) -> String {
        match self {
            Self::Exact(text) => text.clone(),
            Self::Part(text) => format!("{PART_MARK}{text}"),
            Self::Stem(stem) => format!("{MARK}{stem}"),
        }
    }

    /// The stem this lexeme is indexed under as well, if any. A word that is its own stem needs
    /// none, because queries look for the stem as a word too. They do not look for it as a part.
    pub(super) fn stem(&self) -> Option<Self> {
        match self {
            Self::Exact(text) => stem(text).filter(|stem| stem != text),
            Self::Part(text) => stem(text),
            Self::Stem(_) => None,
        }
        .map(Self::Stem)
    }
}
