//! Stemming, chosen by script.

use rust_stemmers::{Algorithm, Stemmer};

/// Shorter words carry no inflection worth removing.
const MIN_CHARS: usize = 3;

/// The scripts that have a stemmer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Script {
    Latin,
    Cyrillic,
    Greek,
    Arabic,
}

impl Script {
    /// The script of a folded letter. Digits and letters without a stemmer have none.
    fn of(c: char) -> Option<Self> {
        match c {
            'a'..='z' => Some(Self::Latin),
            '\u{0430}'..='\u{04FF}' => Some(Self::Cyrillic),
            '\u{03B1}'..='\u{03C9}' => Some(Self::Greek),
            '\u{0620}'..='\u{064A}' => Some(Self::Arabic),
            _ => None,
        }
    }

    fn stemmer(self) -> Stemmer {
        Stemmer::create(match self {
            Self::Latin => Algorithm::English,
            Self::Cyrillic => Algorithm::Russian,
            Self::Greek => Algorithm::Greek,
            Self::Arabic => Algorithm::Arabic,
        })
    }
}

/// The stem of a folded word, or `None` if such words are not stemmed. Words that mix scripts, or
/// letters and digits, are codes and names, and are left alone.
pub(super) fn stem(word: &str) -> Option<String> {
    let script = Script::of(word.chars().next()?)?;
    let is_long_enough = word.chars().nth(MIN_CHARS - 1).is_some();
    if !is_long_enough || word.chars().any(|c| Script::of(c) != Some(script)) {
        return None;
    }
    let stem = script.stemmer().stem(word).into_owned();
    (!stem.is_empty()).then_some(stem)
}

/// The first letter the stem of `word` will have, if that is certain: the English and Russian
/// stemmers only change endings. Lets callers skip words that cannot have the stem they look for.
pub(super) fn stem_initial(word: &str) -> Option<char> {
    let first = word.chars().next()?;
    match Script::of(first)? {
        Script::Latin | Script::Cyrillic => Some(first),
        Script::Greek | Script::Arabic => None,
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
            ("οδοσ", "οδ"),
        ] {
            assert_eq!(stem(word).as_deref(), Some(expected), "{word}");
        }
        assert_eq!(stem("الكتاب"), stem("كتاب"));
    }

    #[test]
    fn leaves_codes_short_words_and_other_scripts_alone() {
        for word in ["as", "abc123s", "aбвs", "שלום", "हिन्दी", ""] {
            assert_eq!(stem(word), None, "{word}");
        }
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(20_000))]

        #[test]
        fn stemmers_never_panic(
            word in "[a-z]{0,20}|[а-яёіїєґ]{0,20}|[α-ω]{0,20}|[\u{620}-\u{64A}]{0,20}",
        ) {
            let _ = stem(&word);
        }

        #[test]
        fn stems_begin_as_announced(word in "[a-z]{3,16}|[а-яіїєґ]{3,16}") {
            prop_assert_eq!(stem(&word).unwrap().chars().next(), stem_initial(&word));
        }
    }
}
