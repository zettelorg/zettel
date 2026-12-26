//! The text analyzer behind full-text search.
//!
//! Pages and queries go through the same code, so both sides always agree on what a word is.
//! Postgres only stores and matches the result: nothing here uses its dictionaries, and nothing
//! here runs SQL.
//!
//! | Need                                 | Entry point         |
//! | ------------------------------------ | ------------------- |
//! | the `tsvector` of a page             | [`index_page`]      |
//! | the `tsquery` of what a user typed   | [`parse_query`]     |
//! | the text shown under a result        | [`build_snippet`]   |
//! | a title with highlights              | [`highlight_title`] |
//! | the trigram key of a title           | [`title_key`]       |
//! | very long pages                      | [`LimitedPages`]    |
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
//! # Limits of Postgres
//!
//! A lexeme holds 256 positions. The next ones go to another lexeme, `the~1`, then `the~2`, and
//! sequences look there too, so repetition costs nothing. A `tsvector` holds about 16,000
//! positions. Words after that are found, but sequences of them are not. [`Coverage`] marks such
//! pages, and [`SearchQuery::limited_pages`] says how a query finds them: most queries like any
//! other page, and queries for sequences or with exclusions in two steps.
//!
//! 1. Find candidates with [`CandidateSearch::tsquery`], which ignores the order of words.
//! 2. Turn them into results with [`CandidateSearch::confirm`], which reads their text, up to a
//!    limit per search.
//!
//! # Searching as you type
//!
//! With [`LastWord::InProgress`] the last word also matches longer words, and the first letter of
//! a further word is ignored. A single digit is different: it stays exact, because `Milestone 5`
//! is complete. So on the way to `Milestone 12`, `Milestone 1` may find nothing. The same can
//! happen in the middle of a Korean syllable. The interface is expected to keep showing the
//! previous results when a keystroke finds nothing, until the typing stops.

mod block;
mod candidate;
mod clause;
mod excerpt;
mod fold;
mod lexeme;
mod literal;
mod matcher;
mod query;
mod render;
mod runs;
mod snippet;
mod stem;
mod terms;
mod title;
mod token;
mod tsvector;
mod window;
mod words;

#[cfg(test)]
mod testing;

pub use block::{Block, BlockKind};
pub use candidate::{
    Candidate, CandidateSearch, CandidateTsQuery, Completeness, Confirmation, Confirmed,
    LimitedPages,
};
pub use query::{LastWord, NothingToSearch, ParsedQuery, SearchQuery, parse_query};
pub use render::{SearchIn, TsQueryLiteral};
pub use snippet::{Edge, Emphasis, Segment, Snippet, SnippetWidth, build_snippet, highlight_title};
pub use stem::stem;
pub use terms::{Pattern, PhraseWord, QueryTerm, Quoting, WordEnd};
pub use title::{TitleKey, title_key};
pub use tsvector::{Coverage, IndexedPage, TsVectorLiteral, index_page};
pub use words::{JoinedWords, PageToken, Place, TitleWord, TitleWords, page_tokens, title_words};

/// The version of the analyzer's output.
///
/// **Bump this in every change that alters what [`index_page`] or [`title_key`] returns for any
/// input**: word splitting, folding, stemming, lexeme format, positions, limits, or an upgrade of a
/// Unicode or stemmer dependency. Store it with each indexed page. A page whose stored version
/// differs was built by another analyzer and must be re-indexed, or queries may miss it. Changes
/// to query parsing or snippets alone need no bump.
pub const ANALYZER_VERSION: AnalyzerVersion = AnalyzerVersion(4);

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
