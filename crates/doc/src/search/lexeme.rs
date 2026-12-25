//! The lexemes a token is indexed under, and how they are written in Postgres literals.

use super::stem::{has_stem, stem};
use super::token::{Token, TokenKind};

/// Marks a stem. No folded word contains it, so stems never collide with words as written.
const STEM_MARK: char = '~';

/// Something a page can contain and a query can ask for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Lexeme {
    /// A folded word, or a pair of characters.
    Exact(String),
    /// The stem of a word that is not its own stem.
    Stem(String),
}

impl Lexeme {
    /// The stem lexeme `token` is indexed under besides its text, if any.
    pub(super) fn stem_of(token: &Token) -> Option<Self> {
        stem_text(token)
            .filter(|stem| *stem != token.text)
            .map(Self::Stem)
    }

    /// Whether `token` is indexed under this lexeme.
    pub(super) fn is_in(&self, token: &Token) -> bool {
        match self {
            Self::Exact(text) => token.text == *text,
            Self::Stem(stem) => {
                token.kind == TokenKind::Word && token.text != *stem && has_stem(&token.text, stem)
            }
        }
    }

    /// The lexeme as Postgres stores it.
    pub(super) fn stored(&self) -> String {
        match self {
            Self::Exact(text) => text.clone(),
            Self::Stem(stem) => format!("{STEM_MARK}{stem}"),
        }
    }
}

/// The stem of `token`, even if it equals the token's text. `None` if its kind is never stemmed.
pub(super) fn stem_text(token: &Token) -> Option<String> {
    match token.kind {
        TokenKind::Word => stem(&token.text),
        TokenKind::Pair { .. } | TokenKind::Last => None,
    }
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
