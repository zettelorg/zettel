//! The text analyzer behind full-text search.
//!
//! Pages and queries go through the same code, so both sides always agree on what a word is.
//! Postgres only stores and matches the result: nothing here uses its dictionaries, and nothing
//! here runs SQL.
//!
//! | Need                                 | Entry point       |
//! | ------------------------------------ | ----------------- |
//! | the `tsvector` of a page             | [`index_page`]    |
//! | the `tsquery` of what a user typed   | [`parse_query`]   |
//! | the text shown under a result        | [`build_snippet`] |
//! | highlights in a short text (a title) | [`highlight`]     |
//! | the trigram key of a title           | [`title_key`]     |
//!
//! # Words
//!
//! A word is a run of letters, digits and the marks attached to them. Every other character
//! separates words, which is stricter than Unicode's own word boundaries (UAX #29): those keep
//! `example.com` and `user_name` whole and would hide the parts from search. In a query such a
//! compound becomes a phrase, so `example.com` still finds only `example` directly followed by
//! `com`.
//!
//! An apostrophe separates too (`l'avion` contains `avion`), except in English contractions: `n't`
//! joins its word (`dont`), and `'s 'd 'm 'll 're 've` are dropped (`Jon's` is `jon`).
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
//! | Script                                              | Treatment                      |
//! | --------------------------------------------------- | ------------------------------ |
//! | Latin                                               | English stemmer                |
//! | Cyrillic                                            | Russian stemmer                |
//! | Greek, Arabic                                       | their own stemmers             |
//! | Chinese, Japanese, Korean, Thai, Lao, Khmer, Burmese | overlapping two-character tokens |
//! | everything else                                     | the folded word                |
//!
//! The cost is that inflections of, say, German or French words are mostly not unified. Such words
//! are still found as written, without accents, and by prefix. The gain is that the same word
//! always gets the same treatment, with no per-page or per-workspace setting that can go stale.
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

mod fold;
mod lexeme;
mod query;
mod render;
mod snippet;
mod stem;
mod title;
mod token;
mod tsvector;

pub use query::{LastWord, NothingToSearch, ParsedQuery, SearchQuery, parse_query};
pub use render::{SearchIn, TsQueryLiteral};
pub use snippet::{Edge, Emphasis, Segment, Snippet, SnippetWidth, build_snippet, highlight};
pub use title::{TitleKey, title_key};
pub use tsvector::{Block, BlockKind, Coverage, IndexedPage, TsVectorLiteral, index_page};

/// The version of the analyzer's output.
///
/// **Bump this in every change that alters what [`index_page`] or [`title_key`] returns for any
/// input**: word splitting, folding, stemming, lexeme format, positions, limits, or an upgrade of a
/// Unicode or stemmer dependency. Store it with each indexed page. A page whose stored version
/// differs was built by another analyzer and must be re-indexed, or queries may miss it. Changes
/// to query parsing or snippets alone need no bump.
pub const ANALYZER_VERSION: AnalyzerVersion = AnalyzerVersion(1);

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
