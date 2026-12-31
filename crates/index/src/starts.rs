//! How words begin.
//!
//! In a large workspace ten thousands of words begin with one letter, and everybody who searches types one
//! first. So an index also has, for each page, how often a word on it begins with some one, two or three
//! letters.

use zettel_text::{is_word_token, part_token};

/// The longest beginning that is stored, in letters. Longer ones have few enough words to read each.
const LONGEST: usize = 3;

/// Whether the pages with a word that begins with `token` are stored under it.
pub(crate) fn is_stored(token: &str) -> bool {
    word(token).is_some_and(|word| !word.is_empty() && word.chars().nth(LONGEST).is_none())
}

/// The beginnings that a token is stored under. A stem has none, because nobody looks for the beginning of
/// one.
pub(crate) fn starts(token: &str) -> impl Iterator<Item = &str> {
    let word = word(token).unwrap_or_default();
    let mark = token.len() - word.len();
    let ends = word
        .char_indices()
        .map(move |(at, c)| mark + at + c.len_utf8());
    ends.take(LONGEST).filter_map(|end| token.get(..end))
}

/// The word that a token stands for, if it is a word as written or one inside a name.
fn word(token: &str) -> Option<&str> {
    if is_word_token(token) {
        Some(token)
    } else {
        token.strip_prefix(&part_token(""))
    }
}

#[cfg(test)]
mod tests {
    use zettel_text::form_tokens;

    use super::*;

    #[test]
    fn every_stored_beginning_is_one_of_the_word() {
        let of = |token: &str| starts(token).map(str::to_owned).collect::<Vec<_>>();
        assert_eq!(of("étés"), ["é", "ét", "été"]);
        assert_eq!(of("東京"), ["東", "東京"]);
        assert_eq!(of("a"), ["a"]);
        let of_name = ["n", "na", "nam"].map(part_token);
        assert_eq!(of(&part_token("name")), of_name);
        assert_eq!(of(&form_tokens("run")[1]), [""; 0]);
        for token in ["naming", "東京", "a"]
            .map(str::to_owned)
            .into_iter()
            .chain([part_token("ab")])
        {
            assert!(starts(&token).all(is_stored), "{token}");
        }
        assert!(!is_stored("abcd") && !is_stored(&part_token("abcd")) && !is_stored(""));
        assert!(!is_stored(&part_token("")) && !is_stored(&form_tokens("a")[1]));
    }
}
