//! Stemming, chosen by script.

use std::panic::catch_unwind;

use rust_stemmers::{Algorithm, Stemmer};

/// Shorter words carry no inflection worth removing.
const MIN_CHARS: usize = 3;

/// The scripts whose words are stemmed.
///
/// Greek is not one of them. The Greek stemmer of `rust-stemmers` 1.2.0 panics on some words, such
/// as `ισαισα`, because it reuses the end of a slice after changing the text. When that happens
/// depends on many earlier steps and cannot be told from the word. The stemmers used here do not
/// contain that operation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Arabic,
}

impl Script {
    /// The script of a folded letter. Digits and letters without a stemmer have none.
    fn of(c: char) -> Option<Self> {
        match c {
            'a'..='z' => Some(Self::Latin),
            '\u{0430}'..='\u{04FF}' => Some(Self::Cyrillic),
            '\u{0620}'..='\u{064A}' => Some(Self::Arabic),
            _ => None,
        }
    }

    fn stemmer(self) -> Stemmer {
        Stemmer::create(match self {
            Self::Latin => Algorithm::English,
            Self::Cyrillic => Algorithm::Russian,
            Self::Arabic => Algorithm::Arabic,
        })
    }
}

/// The stem of a folded word, or `None` if such words are not stemmed. Words with one stem are forms
/// of each other. The stem need not be a word, and can be the word itself. Words that mix scripts, or
/// letters and digits, are codes and names, and are left alone.
///
/// No panic is known for these stemmers. If one happens all the same, the word counts as having no
/// stem, for pages and queries alike, so that no text can bring down the caller.
pub fn stem(word: &str) -> Option<String> {
    let script = Script::of(word.chars().next()?)?;
    let is_long_enough = word.chars().nth(MIN_CHARS - 1).is_some();
    if !is_long_enough || word.chars().any(|c| Script::of(c) != Some(script)) {
        return None;
    }
    let stem = catch_unwind(|| script.stemmer().stem(word).into_owned()).ok()?;
    (!stem.is_empty()).then_some(stem)
}

/// The first letter the stem of `word` will have, if that is certain: the English and Russian
/// stemmers only change endings. Lets callers skip words that cannot have the stem they look for.
pub(super) fn stem_initial(word: &str) -> Option<char> {
    let first = word.chars().next()?;
    match Script::of(first)? {
        Script::Latin | Script::Cyrillic => Some(first),
        Script::Arabic => None,
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn stems_by_script() {
        for (word, expected) in [
            ("running", "run"),
            ("notes", "note"),
            ("книгами", "книг"),
            ("книга", "книг"),
        ] {
            assert_eq!(stem(word).as_deref(), Some(expected), "{word}");
        }
        assert_eq!(stem("الكتاب"), stem("كتاب"));
    }

    #[test]
    fn leaves_codes_short_words_and_other_scripts_alone() {
        for word in [
            "as",
            "abc123s",
            "aбвs",
            "שלום",
            "οδοσ",
            "ισαισα",
            "हिन्दी",
            "",
        ] {
            assert_eq!(stem(word), None, "{word}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20_000))]

        #[test]
        fn stemmers_never_panic(
            word in "[a-z]{0,20}|[а-яёіїєґ]{0,20}|[\u{620}-\u{64A}]{0,20}",
        ) {
            let _ = stem(&word);
        }

        #[test]
        fn stems_begin_as_announced(word in "[a-z]{3,16}|[а-яіїєґ]{3,16}") {
            prop_assert_eq!(stem(&word).unwrap().chars().next(), stem_initial(&word));
        }
    }
}
