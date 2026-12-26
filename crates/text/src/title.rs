//! The trigram key of a title.

use super::fold::{ZERO_WIDTH_SPACE, extends_word, fold, is_apostrophe};
use super::literal::text_type;

text_type! {
    /// A folded title for trigram matching: folded words with one space between them.
    ///
    /// It is never empty and contains only letters, digits, marks and single spaces. So it is safe
    /// to put between `%` signs in a `LIKE` pattern: it neither is a wildcard nor matches
    /// everything.
    TitleKey
}

/// The key of a title, and equally of the text to look titles up by. Words are not stemmed, and
/// apostrophes are removed rather than split at, so `Jon's` can be found as `jons`.
///
/// `None` if there is no word, as in a lone emoji. Store such a title without a key, and look up
/// nothing for such an input.
#[must_use]
pub fn title_key(title: &str) -> Option<TitleKey> {
    let words: Vec<String> = title
        .split(separates_words)
        .map(fold)
        .filter(|word| !word.is_empty())
        .collect();
    (!words.is_empty()).then(|| TitleKey(words.join(" ")))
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
        ] {
            let found = title_key(title);
            assert_eq!(found.as_ref().map(TitleKey::as_str), Some(key), "{title}");
        }
    }

    #[test]
    fn titles_without_words_have_no_key() {
        for title in ["", " ", "🎉", "— %_ …", "'", "\u{301}\u{200B}", "ʼ", "ـ"] {
            assert_eq!(title_key(title), None, "{title:?}");
        }
    }
}
