//! How an index names what is not a word as written.

use super::lexeme::Lexeme;

/// What the inflections of a word are indexed under, by what [`inflected`](crate::inflected) says of them. The word that is
/// just that is not: look for it as a word too.
#[must_use]
pub fn form_tokens(form: &str) -> [String; 2] {
    [form.to_owned(), Lexeme::Form(form.to_owned()).stored()]
}

/// What every word with a [`stem`](crate::stem()) is indexed under.
#[must_use]
pub fn stem_tokens(stem: &str) -> [String; 3] {
    let [word, form] = form_tokens(stem);
    [word, form, Lexeme::Stem(stem.to_owned()).stored()]
}

/// What the words that are akin are indexed under, by what [`kin`](crate::kin()) leaves of them.
#[must_use]
pub fn kin_tokens(kin: &str) -> [String; 4] {
    let [word, form, stem] = stem_tokens(kin);
    [word, form, stem, Lexeme::Kin(kin.to_owned()).stored()]
}

/// What a folded word inside a `camelCase` name is indexed under.
#[must_use]
pub fn part_token(word: &str) -> String {
    Lexeme::Part(word.to_owned()).stored()
}

/// What a title is indexed under for the first letters of its words.
#[must_use]
pub fn initials_token(initials: &str) -> String {
    Lexeme::Initials(initials.to_owned()).stored()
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
        assert!(has(&part_token("names")) && has(&form_tokens("name")[1]));
        let words = tokens.iter().filter(|token| is_word_token(&token.lexeme));
        let words: Vec<_> = words.map(|token| token.lexeme.as_str()).collect();
        assert_eq!(words, ["getusernames"]);
    }
}
