//! Finding short names, such as those of tags, by a part of them.

use unicode_normalization::UnicodeNormalization as _;

use super::fold::{extends_word, fold, is_apostrophe};
use super::symbol::is_emoji;

/// A name, or a part of one, without its case and its accents, as search folds words. What stands between the
/// words counts, so `C++` is not `C`; all white space is the same.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FoldedName(String);

impl FoldedName {
    #[must_use]
    pub fn of(name: &str) -> Self {
        let mut folded = String::with_capacity(name.len());
        for piece in name.split_inclusive(|c| !is_in_a_word(c)) {
            let end = piece.chars().next_back().filter(|c| !is_in_a_word(*c));
            let word = end.map_or(piece, |c| &piece[..piece.len() - c.len_utf8()]);
            folded.push_str(&fold(word));
            match end {
                None => {}
                Some(c) if c.is_whitespace() => {
                    if !folded.ends_with(' ') {
                        folded.push(' ');
                    }
                }
                Some(c) if is_apostrophe(c) => folded.push('\''),
                Some(c) => folded.extend(c.nfkc()),
            }
        }
        Self(folded.trim().to_owned())
    }

    /// Whether `part` is somewhere in this name, also in the middle of a word. Nothing is a part of every name.
    #[must_use]
    pub fn contains(&self, part: &Self) -> bool {
        self.0.contains(&part.0)
    }
}

fn is_in_a_word(c: char) -> bool {
    (c.is_alphanumeric() && !is_apostrophe(c)) || extends_word(c) || is_emoji(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_found_by_any_part_of_it() {
        for (name, part, is_found) in [
            ("Café au lait", "cafe", true),
            ("Cafe\u{301} au lait", "CAFÉ AU", true),
            ("Café au lait", "fé\u{a0} AU", true),
            ("Café au lait", "caféau", false),
            ("Straße", "STRASS", true),
            ("Ｒｅｃｉｐｅｓ", "recipes", true),
            ("Gus’s book", "gus's", true),
            ("C++", "c++", true),
            ("C#", "c+", false),
            ("C", "c++", false),
            ("Rock\u{200d} & Roll", "k & r", true),
            ("🎂 Birthdays", "🎂", true),
            ("料理レシピ", "レシ", true),
            ("Soup", "", true),
            ("Soup", " \t ", true),
            ("Soup", "bread", false),
        ] {
            let (name, part) = (FoldedName::of(name), FoldedName::of(part));
            assert_eq!(name.contains(&part), is_found, "{name:?} {part:?}");
        }
    }
}
