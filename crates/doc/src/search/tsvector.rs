//! Building the `tsvector` of a page within the limits of Postgres.

use std::collections::HashMap;
use std::fmt::{self, Write as _};
use std::ops::ControlFlow;

use super::lexeme::{Lexeme, push_quoted, volume};
use super::token::{Group, groups};

/// The highest position a `tsvector` can hold.
const MAX_POSITION: u16 = 16_383;
/// The last position given to a single word. Words after it all share [`MAX_POSITION`]. The gap is
/// wider than any distance a query asks for (2), so phrases never match across it by accident.
const LAST_PRECISE_POSITION: u16 = MAX_POSITION - 3;
/// The most positions a `tsvector` keeps for one lexeme. Further ones go to another lexeme, a
/// volume of the first.
const POSITIONS_PER_VOLUME: usize = 256;
/// The most bytes that marking a volume adds to a lexeme. There are at most 64 volumes.
const VOLUME_MARK_BYTES: usize = 3;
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

/// How much of a page its `tsvector` covers. Ordered from best to worst. Store it with the page:
/// it decides how the page must be searched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Coverage {
    /// All of it. [`SearchQuery::to_tsquery`](super::SearchQuery::to_tsquery) is exact. This does
    /// not depend on how often a word is repeated.
    Full,
    /// Every word and every compound such as `192.168.1.20` is found, but not every sequence:
    /// quoted phrases, and three or more characters of Chinese, Japanese or Korean, may be missed
    /// towards the end. The page has more than about 16,000 words, or characters of those
    /// languages. Search it with [`SearchQuery::candidates`](super::SearchQuery::candidates).
    PhrasesLimited,
    /// The page has more distinct words than fit in the 1 MB of a `tsvector`, so words that occur
    /// only towards its end are not in the index. No query finds the page by them, and an
    /// exclusion does not see them. Search it like [`Self::PhrasesLimited`], which rejects pages
    /// with excluded words, but some matching pages stay missing.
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
    lexeme: String,
    positions: Vec<Position>,
    /// The entry of this lexeme's stem, if it has one of its own.
    stem: Option<usize>,
}

/// The page is full.
struct Full;

#[derive(Debug)]
struct Lexicon {
    /// Stored lexeme to index in `entries`.
    ids: HashMap<String, usize>,
    /// In order of first use.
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
        let before = self.next_position;
        for group in groups(text) {
            if self.add_group(group, weight).is_err() {
                self.coverage = Coverage::WordsMissing;
                return ControlFlow::Break(());
            }
        }
        if self.next_position > before {
            // An unused position between texts keeps phrases from matching across them.
            self.next_position += 1;
        }
        ControlFlow::Continue(())
    }

    fn add_group(&mut self, group: Group, weight: Weight) -> Result<(), Full> {
        let mut joined = group.joined;
        for token in group.tokens {
            let position = Position {
                at: self.take_position(),
                weight,
            };
            let compound = joined.take().map(|joined| Lexeme::Exact(joined.text));
            let parts = token.parts.into_iter().map(Lexeme::Part);
            for lexeme in std::iter::once(Lexeme::Exact(token.text))
                .chain(parts)
                .chain(compound)
            {
                self.add_lexeme(&lexeme, position)?;
            }
        }
        Ok(())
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

    /// Adds a lexeme and its stem, or neither.
    fn add_lexeme(&mut self, lexeme: &Lexeme, position: Position) -> Result<(), Full> {
        let stored = lexeme.stored();
        let id = match self.ids.get(&stored) {
            Some(id) => *id,
            None => self.insert(stored, lexeme.stem())?,
        };
        let stem = self.entries.get(id).and_then(|entry| entry.stem);
        self.add_position(id, position)?;
        stem.map_or(Ok(()), |stem| self.add_position(stem, position))
    }

    fn insert(&mut self, stored: String, stem: Option<Lexeme>) -> Result<usize, Full> {
        let stem = stem.map(|stem| stem.stored());
        let new_stem = stem.as_ref().filter(|stem| !self.ids.contains_key(*stem));
        let stem_bytes = new_stem.map_or(0, |stem| stem.len() + LEXEME_OVERHEAD);
        self.reserve(stored.len() + LEXEME_OVERHEAD + stem_bytes)?;
        let stem = stem.map(|stem| self.entry_id(stem));
        let id = self.entry_id(stored);
        if let Some(entry) = self.entries.get_mut(id) {
            entry.stem = stem;
        }
        Ok(id)
    }

    fn entry_id(&mut self, lexeme: String) -> usize {
        *self.ids.entry(lexeme).or_insert_with_key(|lexeme| {
            self.entries.push(Entry {
                lexeme: lexeme.clone(),
                positions: Vec::new(),
                stem: None,
            });
            self.entries.len() - 1
        })
    }

    fn add_position(&mut self, id: usize, position: Position) -> Result<(), Full> {
        let Some(entry) = self.entries.get(id) else {
            return Ok(());
        };
        // A lexeme that is findable already gains nothing from the shared last position. And two
        // words at one position can have the same stem.
        let is_useless = |last: &Position| position.at == MAX_POSITION || position.at == last.at;
        if entry.positions.last().is_some_and(is_useless) {
            return Ok(());
        }
        self.reserve(match entry.positions.len() {
            // Paid for when the lexeme was inserted.
            0 => 0,
            n if n.is_multiple_of(POSITIONS_PER_VOLUME) => {
                entry.lexeme.len() + VOLUME_MARK_BYTES + LEXEME_OVERHEAD
            }
            _ => POSITION_BYTES,
        })?;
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
        let mut out = String::with_capacity(self.bytes * 2);
        for entry in &self.entries {
            for (number, positions) in entry.positions.chunks(POSITIONS_PER_VOLUME).enumerate() {
                if !out.is_empty() {
                    out.push(' ');
                }
                match number {
                    0 => push_quoted(&entry.lexeme, &mut out),
                    _ => push_quoted(&volume(&entry.lexeme, number), &mut out),
                }
                push_positions(positions, &mut out);
            }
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
#[path = "tsvector_tests.rs"]
mod tests;
