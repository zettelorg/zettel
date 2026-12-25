//! Building the `tsvector` of a page within the limits of Postgres.

use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::ops::ControlFlow;

use super::lexeme::{Lexeme, push_quoted};
use super::token::{Token, tokenize};

/// The highest position a `tsvector` can hold.
const MAX_POSITION: u16 = 16_383;
/// The last position given to a single word. Words after it all share [`MAX_POSITION`]. The gap is
/// wider than any distance a query asks for (2), so phrases never match across it by accident.
const LAST_PRECISE_POSITION: u16 = MAX_POSITION - 3;
/// The most positions a `tsvector` keeps for one lexeme.
const MAX_POSITIONS_PER_LEXEME: usize = 256;
/// The most bytes of lexemes and positions a `tsvector` can hold.
const MAX_BYTES: usize = (1 << 20) - 1;
/// What a new lexeme costs besides its text: alignment, a position count and one position.
const LEXEME_OVERHEAD: usize = 5;
/// What each further position costs.
const POSITION_BYTES: usize = 2;

/// A part of a page body, in reading order. Phrases do not match across blocks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Block<'a> {
    pub kind: BlockKind,
    pub text: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// Weight B.
    Heading,
    /// Weight D.
    Text,
}

/// A page, ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IndexedPage {
    pub tsvector: TsVectorLiteral,
    pub coverage: Coverage,
}

/// How much of a page its `tsvector` covers. Ordered from best to worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Coverage {
    /// All of it.
    Full,
    /// Every single word is found, but sequences may be missed: quoted phrases, compounds such as
    /// `example.com`, and three or more characters of Chinese, Japanese or Korean. The page is
    /// longer than Postgres can hold positions for (about 16,000 words, or as many characters of
    /// those languages), or repeats a word more than 256 times.
    PhrasesLimited,
    /// Only the beginning of the page is found. The page has more distinct words than fit in the
    /// 1 MB of a `tsvector`.
    WordsMissing,
}

/// The text form of a `tsvector`. Bind it as `text` and cast it: `$1::text::tsvector`.
///
/// Valid by construction: only [`index_page`] makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TsVectorLiteral(String);

impl TsVectorLiteral {
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl fmt::Display for TsVectorLiteral {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Analyzes a page. The title gets weight A and comes first, so it is always covered.
///
/// This never fails. A page too large for a `tsvector` is covered in part, always from the
/// beginning, and says so in [`IndexedPage::coverage`].
pub fn index_page<'a>(title: &str, body: impl IntoIterator<Item = Block<'a>>) -> IndexedPage {
    let mut lexicon = Lexicon::new();
    let mut flow = lexicon.add_text(Weight::A, title);
    for block in body {
        if flow.is_break() {
            break;
        }
        let weight = match block.kind {
            BlockKind::Heading => Weight::B,
            BlockKind::Text => Weight::D,
        };
        flow = lexicon.add_text(weight, block.text);
    }
    IndexedPage {
        tsvector: lexicon.render(),
        coverage: lexicon.coverage,
    }
}

#[derive(Debug, Clone, Copy)]
enum Weight {
    A,
    B,
    D,
}

impl Weight {
    /// `D` is the default and is written without a letter.
    fn suffix(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
            Self::D => "",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Position {
    at: u16,
    weight: Weight,
}

#[derive(Debug)]
struct Entry {
    positions: Vec<Position>,
    /// The entry of this lexeme's stem, if it has one of its own.
    stem: Option<usize>,
}

/// The page is full.
struct Full;

#[derive(Debug)]
struct Lexicon {
    /// Stored lexeme to index in `entries`, which is in order of first use.
    ids: HashMap<String, usize>,
    entries: Vec<Entry>,
    next_position: u16,
    bytes: usize,
    coverage: Coverage,
}

impl Lexicon {
    fn new() -> Self {
        Self {
            ids: HashMap::new(),
            entries: Vec::new(),
            next_position: 1,
            bytes: 0,
            coverage: Coverage::Full,
        }
    }

    fn add_text(&mut self, weight: Weight, text: &str) -> ControlFlow<()> {
        let mut tokens = tokenize(text).peekable();
        if tokens.peek().is_none() {
            return ControlFlow::Continue(());
        }
        for token in tokens {
            let at = self.take_position();
            if self.add_token(token, Position { at, weight }).is_err() {
                self.coverage = Coverage::WordsMissing;
                return ControlFlow::Break(());
            }
        }
        // An unused position between texts keeps phrases from matching across them.
        self.next_position = self.next_position.saturating_add(1);
        ControlFlow::Continue(())
    }

    fn take_position(&mut self) -> u16 {
        if self.next_position > LAST_PRECISE_POSITION {
            self.coverage = self.coverage.max(Coverage::PhrasesLimited);
            return MAX_POSITION;
        }
        let position = self.next_position;
        self.next_position += 1;
        position
    }

    /// Adds a token under its text and its stem, or not at all.
    fn add_token(&mut self, token: Token, position: Position) -> Result<(), Full> {
        let id = match self.ids.get(&token.text) {
            Some(id) => *id,
            None => self.insert_token(token)?,
        };
        let stem = self.entries.get(id).and_then(|entry| entry.stem);
        self.add_position(id, position)?;
        stem.map_or(Ok(()), |stem| self.add_position(stem, position))
    }

    fn insert_token(&mut self, token: Token) -> Result<usize, Full> {
        let stem = Lexeme::stem_of(&token).map(|lexeme| lexeme.stored());
        let new_stem = stem.as_ref().filter(|stem| !self.ids.contains_key(*stem));
        let stem_bytes = new_stem.map_or(0, |stem| stem.len() + LEXEME_OVERHEAD);
        self.reserve(token.text.len() + LEXEME_OVERHEAD + stem_bytes)?;
        let stem = stem.map(|stem| self.entry_id(stem));
        let id = self.entry_id(token.text);
        if let Some(entry) = self.entries.get_mut(id) {
            entry.stem = stem;
        }
        Ok(id)
    }

    fn entry_id(&mut self, lexeme: String) -> usize {
        *self.ids.entry(lexeme).or_insert_with(|| {
            self.entries.push(Entry {
                positions: Vec::new(),
                stem: None,
            });
            self.entries.len() - 1
        })
    }

    fn add_position(&mut self, id: usize, position: Position) -> Result<(), Full> {
        let used = self
            .entries
            .get(id)
            .map_or(0, |entry| entry.positions.len());
        if used > 0 {
            if position.at == MAX_POSITION {
                // The lexeme is findable already, and a shared position is no use to phrases.
                return Ok(());
            }
            if used >= MAX_POSITIONS_PER_LEXEME {
                self.coverage = self.coverage.max(Coverage::PhrasesLimited);
                return Ok(());
            }
            // The first position was paid for when the lexeme was inserted.
            self.reserve(POSITION_BYTES)?;
        }
        if let Some(entry) = self.entries.get_mut(id) {
            entry.positions.push(position);
        }
        Ok(())
    }

    fn reserve(&mut self, bytes: usize) -> Result<(), Full> {
        if self.bytes + bytes > MAX_BYTES {
            return Err(Full);
        }
        self.bytes += bytes;
        Ok(())
    }

    fn render(&self) -> TsVectorLiteral {
        let mut lexemes: Vec<(&str, usize)> = self
            .ids
            .iter()
            .map(|(lexeme, id)| (lexeme.as_str(), *id))
            .collect();
        lexemes.sort_unstable_by_key(|(_, id)| *id);
        let mut out = String::with_capacity(self.bytes * 2);
        for ((lexeme, _), entry) in lexemes.into_iter().zip(&self.entries) {
            if !out.is_empty() {
                out.push(' ');
            }
            push_quoted(lexeme, &mut out);
            push_positions(&entry.positions, &mut out);
        }
        TsVectorLiteral(out)
    }
}

fn push_positions(positions: &[Position], out: &mut String) {
    let separators = std::iter::once(':').chain(std::iter::repeat(','));
    for (position, separator) in positions.iter().zip(separators) {
        // Writing to a `String` cannot fail.
        let _ = write!(
            out,
            "{separator}{}{}",
            position.at,
            position.weight.suffix()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(text: &str) -> [Block<'_>; 1] {
        [Block {
            kind: BlockKind::Text,
            text,
        }]
    }

    #[test]
    fn weights_and_positions_follow_the_page() {
        let page = index_page(
            "Running shoes",
            [
                Block {
                    kind: BlockKind::Heading,
                    text: "Run",
                },
                Block {
                    kind: BlockKind::Text,
                    text: "東京 run",
                },
            ],
        );
        assert_eq!(
            page.tsvector.as_str(),
            "'~run':1A 'running':1A '~shoe':2A 'shoes':2A 'run':4B,8 '東京':6 '京':7"
        );
        assert_eq!(page.coverage, Coverage::Full);
    }

    #[test]
    fn an_empty_page_is_an_empty_vector() {
        assert_eq!(index_page("", body(" … ")).tsvector.as_str(), "");
    }

    #[test]
    fn words_past_the_position_limit_are_found_but_not_in_phrases() {
        let mut text: String = (0..20_000).map(|n| format!("w{} ", n % 5_000)).collect();
        text.push_str("last");
        let page = index_page("", body(&text));
        assert_eq!(page.coverage, Coverage::PhrasesLimited);
        assert!(page.tsvector.as_str().ends_with(" 'last':16383"));
        assert!(page.tsvector.as_str().contains("'w1':2,5002,10002,15002 "));
    }

    #[test]
    fn repeated_words_keep_the_first_256_positions() {
        let page = index_page("", body(&"word ".repeat(300)));
        assert_eq!(page.coverage, Coverage::PhrasesLimited);
        assert!(page.tsvector.as_str().ends_with(",255,256"));
    }

    #[test]
    fn oversized_pages_keep_the_title_and_the_beginning() {
        let text: String = (0..200_000).map(|n| format!("word{n} ")).collect();
        let page = index_page("Title", body(&text));
        assert_eq!(page.coverage, Coverage::WordsMissing);
        assert!(
            page.tsvector
                .as_str()
                .starts_with("'~titl':1A 'title':1A 'word0':3 ")
        );
        assert!(!page.tsvector.as_str().contains("'word199999'"));
    }
}
