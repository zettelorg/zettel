//! How an index names what is not a word as written.

use super::lexeme::Lexeme;

/// What every form of a word is indexed under, by their stem. A word that is its own stem is not: look
/// for the stem as a word too.
#[must_use]
pub fn stem_token(stem: &str) -> String {
    Lexeme::Stem(stem.to_owned()).stored()
}

/// What a folded word inside a `camelCase` name is indexed under.
#[must_use]
pub fn part_token(word: &str) -> String {
    Lexeme::Part(word.to_owned()).stored()
}

/// Whether a token is a word as somebody wrote it, or a compound in one word, and no stem and no part of
/// a name.
#[must_use]
pub fn is_word_token(token: &str) -> bool {
    !token.starts_with(Lexeme::MARKS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::page_tokens;

    #[test]
    fn stems_and_parts_are_named_as_pages_have_them() {
        let tokens = page_tokens("getUserNames", [], []).collect::<Vec<_>>();
        let has = |wanted: &str| tokens.iter().any(|token| token.lexeme == wanted);
        assert!(has(&part_token("names")) && has(&stem_token("name")));
        let words = tokens.iter().filter(|token| is_word_token(&token.lexeme));
        let words: Vec<_> = words.map(|token| token.lexeme.as_str()).collect();
        assert_eq!(words, ["getusernames"]);
    }
}
