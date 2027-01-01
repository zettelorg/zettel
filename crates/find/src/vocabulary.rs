//! Which words there are, and how common they are.

use zettel_text::WordEnd;

use crate::terms::Form;

/// The words of the pages that somebody searches.
///
/// **Security rule: an implementation knows nothing but pages that the person who searches may read.**
/// Every number and word from here can show: in the order of the results, in a spelling that is
/// offered, in whether anything is found at all. A count that includes a hidden page lets anybody
/// find out, one guess at a time, what is written there. In the browser this holds by itself, because
/// the index there has no other titles.
pub trait Vocabulary {
    /// The number of pages.
    fn pages(&self) -> u32;

    /// How many pages have `word`, or for [`WordEnd::Open`] a word that begins with it.
    fn count(&self, word: &str, end: WordEnd) -> u32;

    /// How many pages have a word with this in common with its inflections, as [`zettel_text::inflected`] gives it.
    fn count_forms(&self, stem: &str) -> u32;

    /// How many pages have a word with this [`stem`](zettel_text::stem), or of which [`kin`](zettel_text::kin) leaves it.
    fn count_akin(&self, word: &str) -> u32;

    /// The words that `word` may be a misspelling of, in any order: those within `most` errors, but
    /// not the word itself. For [`WordEnd::Open`] it is compared with the best beginning of each,
    /// and those that do begin with it are left out.
    fn similar(&self, word: &str, most: Errors, end: WordEnd, first: FirstLetter) -> Vec<Similar>;

    /// The words of at least [`COMPOUND_WORD`](crate::constants::COMPOUND_WORD) letters that end with `part`,
    /// in any order, each with the number of its pages.
    fn ending_with(&self, part: &str) -> Vec<(String, u32)>;

    /// The same for a misspelling of `word`, within `most` errors.
    fn ending_like(&self, word: &str, most: Errors) -> Vec<Similar>;
}

/// The number of typing errors between two words: letters left out, added or replaced, and
/// neighbours swapped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Errors {
    One,
    Two,
}

/// Which first letters a similar word may have. There are twenty times as many words with any as with the same,
/// and hardly anybody gets the first letter wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FirstLetter {
    Same,
    Any,
}

/// A word that is spelled almost like another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Similar {
    pub word: String,
    pub errors: Errors,
    /// How many pages have it.
    pub pages: u32,
}

impl Errors {
    #[must_use]
    pub const fn count(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
        }
    }
}

/// How many pages have `form` at most. Whether the words of a phrase are side by side is not known.
pub(crate) fn count_form(form: &Form, words: &dyn Vocabulary) -> u32 {
    let least = |counts: &mut dyn Iterator<Item = u32>| counts.min().unwrap_or(0);
    match form {
        Form::Word(word) => words.count(&word.text, word.end),
        Form::Stem(stem) => words.count_forms(stem),
        Form::Akin(word) => words.count_akin(word),
        // Which titles there are is not known.
        Form::Initials(_) => 0,
        Form::Phrase(phrase) => least(
            &mut phrase
                .iter()
                .map(|word| words.count(&word.pattern.text, word.pattern.end)),
        ),
        Form::All(parts) => least(&mut parts.iter().map(|word| words.count(&word.text, word.end))),
    }
}
