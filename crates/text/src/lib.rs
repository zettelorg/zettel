//! The text analyzer behind full-text search.
//!
//! Pages and queries go through the same code, so both sides always agree on what a word is. The
//! search index only stores and matches the result; it has no tokenizer or stemmer of its own.
//!
//! | Need                                 | Entry point                      |
//! | ------------------------------------ | -------------------------------- |
//! | what a page is indexed by            | [`page_tokens`]                  |
//! | how the index names stems and parts  | [`stem_token`], [`part_token`]   |
//! | the words of a title                 | [`title_words`]                  |
//! | what a user typed                    | [`parse_query`]                  |
//! | its terms, one by one                | [`SearchQuery::terms`]           |
//! | the text shown under a result        | [`build_snippet`]                |
//! | a title with highlights              | [`highlight_title`]              |
//!
//! # Words
//!
//! A word is a run of letters, digits and the marks attached to them. Every other character
//! separates words, which is stricter than Unicode's own word boundaries (UAX #29): those keep
//! `example.com` and `user_name` whole and would hide the parts from search.
//!
//! An apostrophe separates too (`l'avion` contains `avion`), except in English contractions: `n't`
//! joins its word (`dont`), and `'s 'd 'm 'll 're 've` are dropped (`Jon's` is `jon`).
//!
//! An emoji is a word of its own, whatever its skin tone. Bullets, arrows and other signs are not.
//!
//! # Compounds and names
//!
//! Words joined by single dots, dashes or underscores (`wi-fi`, `user_name`, `wiki.example.com`),
//! and numbers joined as dates, times and hardware addresses are, are also indexed as one word:
//! `wifi`, `username`. So all spellings of a compound find each other. Where digits meet, a dot
//! stays between them (`192.168.1.20`, `2026.12.25`), or different numbers would become equal.
//!
//! A query for a compound looks for that one word, or for its parts in sequence. In quotes, only
//! the parts in sequence count, unless digits make the one word unambiguous.
//!
//! The words inside `getUserName` are indexed at the position of the whole, with a `+` in front.
//! Only plain words of a query look there. Quotes and exclusions mean what was typed, so
//! `coffee -java` keeps pages about `JavaScript`.
//!
//! # Folding
//!
//! Compatibility forms are unified (full-width letters, ligatures), case is folded, and accents
//! are removed: `É` is `e`, `ß` is `ss`, `ø` is `o`. Marks that make a different letter rather than
//! an accented one are kept, for example Cyrillic `й` and the vowel signs of Indic scripts.
//!
//! # Languages
//!
//! One workspace mixes languages, often within one page, and a query of one or two words is too
//! short to detect a language from. If the page and the query guessed differently, the page could
//! not be found. So the **script of each word** alone chooses its treatment:
//!
//! | Script                                               | Treatment                        |
//! | ---------------------------------------------------- | -------------------------------- |
//! | Latin                                                | English stemmer                  |
//! | Cyrillic                                             | Russian stemmer                  |
//! | Arabic                                               | Arabic stemmer                   |
//! | Chinese, Japanese, Korean, Thai, Lao, Khmer, Burmese | overlapping two-character tokens |
//! | everything else                                      | the folded word                  |
//!
//! **Word forms in Latin-script languages other than English are matched less well.** A German
//! `Häuser` does not find `Haus`, and a French `chevaux` does not find `cheval`. Such words are
//! still found as written, without accents, and by prefix. The same goes for Cyrillic languages
//! other than Russian, and for Greek, whose available stemmer panics on some words. The gain is that the same word always gets the same treatment, with no
//! per-page or per-workspace setting that can go stale.
//!
//! # Exact and stemmed lexemes
//!
//! Every word is indexed as written (folded). If its stem differs, the stem is stored at the same
//! position with a `~` in front, a character no folded word can contain. `running` is therefore
//! indexed as `running` and `~run`. That keeps three uses apart:
//!
//! - a plain word matches every inflection, and ranks its own spelling higher;
//! - a quoted phrase and an exclusion match only what was typed;
//! - a prefix extends real words: `runni` finds `running`, although no stem starts with it.
//!
//! # Two-character tokens
//!
//! Text without spaces between words is indexed as overlapping pairs, one position per character:
//! `東京都` is `東京`, `京都`, `都`. The last character stands alone so that a one-character query,
//! which is a prefix match, finds it at the end of a run too.
//!
//! # Searching as you type
//!
//! With [`LastWord::InProgress`] the last word also matches longer words, and the first letter of
//! a further word is not required. In the middle of a Korean syllable a query can find nothing for
//! a moment. The interface is expected to keep showing the previous results when a keystroke finds
//! nothing, until the typing stops.

mod block;
mod clause;
mod excerpt;
mod fold;
mod lexeme;
mod matcher;
mod name;
mod query;
mod runs;
mod snippet;
mod stem;
mod symbol;
mod terms;
mod token;
mod tokens;
mod window;
mod words;

#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod testing;

pub use block::{Block, BlockKind, SEARCHED_TEXT};
pub use name::FoldedName;
pub use query::{LastWord, NothingToSearch, ParsedQuery, SearchQuery, is_filler, parse_query};
pub use runs::is_unspaced;
pub use snippet::{Edge, Emphasis, Segment, Snippet, SnippetWidth, build_snippet, highlight_title};
pub use stem::stem;
pub use symbol::is_symbol;
pub use terms::{Need, Pattern, PhraseWord, QueryTerm, Quoting, WordEnd};
pub use tokens::{is_word_token, part_token, stem_token};
pub use words::{JoinedWords, PageToken, Place, TitleWord, TitleWords, page_tokens, title_words};

/// The version of the analyzer's output.
///
/// **Bump this in every change that alters what [`page_tokens`] or [`title_words`] returns for any
/// input**: word splitting, folding, stemming, lexeme format, positions, or an upgrade of a
/// Unicode or stemmer dependency. Store it with each indexed page. A page whose stored version
/// differs was built by another analyzer and must be re-indexed, or queries may miss it. Changes
/// to query parsing or snippets alone need no bump.
pub const ANALYZER_VERSION: AnalyzerVersion = AnalyzerVersion(5);

/// See [`ANALYZER_VERSION`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnalyzerVersion(i16);

impl AnalyzerVersion {
    /// The number to store, sized for a `smallint` column.
    #[must_use]
    pub const fn get(self) -> i16 {
        self.0
    }
}
