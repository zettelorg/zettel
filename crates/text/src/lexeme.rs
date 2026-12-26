//! The lexemes words are indexed under, and how they are written in Postgres literals.

use super::stem::stem;

/// Marks a stem in front of it, and further positions of a lexeme behind it. No folded word
/// contains it, so neither collides with words as written.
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
    /// The lexeme as Postgres stores it.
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

/// Where positions of `stored` go that do not fit in it. `volume` counts from 1.
pub(super) fn volume(stored: &str, volume: usize) -> String {
    format!("{stored}{MARK}{volume}")
}

/// What the volumes of `stored`, and nothing else, begin with.
pub(super) fn volume_prefix(stored: &str) -> String {
    format!("{stored}{MARK}")
}

/// Appends `stored` as a quoted lexeme, in the syntax `tsvector` and `tsquery` share. Folded text
/// holds no quote or backslash; doubling them here means nothing depends on that.
pub(super) fn push_quoted(stored: &str, out: &mut String) {
    out.push('\'');
    for c in stored.chars() {
        if matches!(c, '\'' | '\\') {
            out.push(c);
        }
        out.push(c);
    }
    out.push('\'');
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_doubles_quotes_and_backslashes() {
        let mut out = String::new();
        push_quoted(r"a'b\c", &mut out);
        assert_eq!(out, r"'a''b\\c'");
    }
}
