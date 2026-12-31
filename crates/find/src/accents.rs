//! Whether a name has the typed words with the accents that were typed.

use zettel_text::{TitleWord, title_words};

use crate::score::Accents;
use crate::title::Title;

/// The words that were typed, each with whether it has an accent. They are read once, and compared with very many titles.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TypedWords(Vec<(String, bool)>);

impl TypedWords {
    pub(crate) fn new(text: &str) -> Self {
        let words = title_words(text);
        let accented = words.accented(text);
        let words = words.words.iter().map(TitleWord::text);
        let words = words.enumerate().map(|(at, word)| {
            let is_accented = accented.get(at).copied().unwrap_or_default();
            (word.to_owned(), is_accented)
        });
        Self(words.collect())
    }

    /// A word that a title does not have says nothing. One that it has twice is as it was typed if one of them is.
    pub(crate) fn compare(&self, title: Title<'_>) -> Accents {
        if title.accented.is_empty() && !self.0.iter().any(|(_, is_accented)| *is_accented) {
            return Accents::AsTyped;
        }
        for (typed, is_accented) in &self.0 {
            let (mut is_there, mut is_alike) = (false, false);
            for (at, word) in title.words.iter().enumerate() {
                if word == typed {
                    is_there = true;
                    // Both are written with an accent, or both without.
                    is_alike |= title.accented.get(at).copied().unwrap_or_default() == *is_accented;
                }
            }
            if is_there && !is_alike {
                return Accents::Otherwise;
            }
        }
        Accents::AsTyped
    }
}
