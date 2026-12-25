//! The lexemes words are indexed under, and how they are written in Postgres literals.

/// Marks a stem in front of it, and further positions of a lexeme behind it. No folded word
/// contains it, so neither collides with words as written.
const MARK: char = '~';

/// Something a page can contain and a query can ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lexeme {
    /// A folded word, a compound in one word, or a pair of characters.
    Exact(String),
    /// The stem of a word that is not its own stem.
    Stem(String),
}

impl Lexeme {
    /// The lexeme as Postgres stores it.
    pub(super) fn stored(&self) -> String {
        match self {
            Self::Exact(text) => text.clone(),
            Self::Stem(stem) => format!("{MARK}{stem}"),
        }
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
