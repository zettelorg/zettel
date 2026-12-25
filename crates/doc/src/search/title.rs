//! The trigram key of a title.

use std::fmt;

use super::fold::{ZERO_WIDTH_SPACE, extends_word, fold, is_apostrophe};

/// A folded title for trigram matching: folded words with one space between them.
///
/// It contains only letters, digits, marks and single spaces, so it is also safe to put between
/// `%` signs in a `LIKE` pattern. A title without any word, such as a lone emoji, has an empty key.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TitleKey(String);

impl TitleKey {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl fmt::Display for TitleKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The key of a title, and equally of the text to look titles up by. Words are not stemmed, and
/// apostrophes are removed rather than split at, so `Jon's` can be found as `jons`.
#[must_use]
pub fn title_key(title: &str) -> TitleKey {
    let words: Vec<String> = title
        .split(separates_words)
        .map(fold)
        .filter(|word| !word.is_empty())
        .collect();
    TitleKey(words.join(" "))
}

fn separates_words(c: char) -> bool {
    !(c.is_alphanumeric() || extends_word(c) || is_apostrophe(c) || c == ZERO_WIDTH_SPACE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_folded_words() {
        for (title, key) in [
            ("  Q3 Roadmap: Größe & Café!  ", "q3 roadmap grosse cafe"),
            ("Jon's 100%_done", "jons 100 done"),
            ("東京 — 旅行メモ", "東京 旅行メモ"),
            ("ที่\u{200B}นี่", "ที่นี่"),
            ("🎉", ""),
        ] {
            assert_eq!(title_key(title).as_str(), key, "{title}");
        }
    }
}
