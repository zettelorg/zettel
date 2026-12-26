//! The words of pages and titles, one by one.

use std::ops::Range;

use super::block::{Block, BlockKind};
use super::lexeme::Lexeme;
use super::token::{Token, groups};

/// One thing a page can be found by, and where it is.
///
/// Several can share a position: a word, its stem, the words inside a name, and a compound in one
/// word.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageToken {
    /// A folded word. A stem has a `~` in front and a word inside a `camelCase` name a `+`, neither
    /// of which a folded word contains.
    pub lexeme: String,
    /// Counts the words of the page. Between two texts one position is left out, so that no phrase
    /// matches across them.
    pub position: u32,
    pub place: Place,
}

/// The part of a page a word is in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Place {
    Title,
    /// Another name of the page.
    Name,
    Heading,
    Text,
}

/// Everything a page can be found by, in reading order. It is read as it is asked for, so whoever has
/// enough can stop.
pub fn page_tokens<'a>(
    title: &'a str,
    names: impl IntoIterator<Item = &'a str>,
    body: impl IntoIterator<Item = Block<'a>>,
) -> impl Iterator<Item = PageToken> {
    let names = names.into_iter().map(|name| (Place::Name, name));
    let body = body.into_iter().map(|block| {
        let place = match block.kind {
            BlockKind::Heading => Place::Heading,
            BlockKind::Text => Place::Text,
        };
        (place, block.text)
    });
    let texts = std::iter::once((Place::Title, title))
        .chain(names)
        .chain(body);
    // Counts the words, and one more behind each text that has any.
    let mut position = 0;
    texts
        .flat_map(|(place, text)| lexemes(text).enumerate().map(move |of| (place, of)))
        .flat_map(move |(place, (at, lexemes))| {
            position += if at == 0 && position > 0 { 2 } else { 1 };
            let token = move |lexeme| PageToken {
                lexeme,
                position,
                place,
            };
            lexemes.into_iter().map(token)
        })
}

/// What is indexed at each position of `text`.
fn lexemes(text: &str) -> impl Iterator<Item = Vec<String>> {
    groups(text).flat_map(|group| {
        let mut joined = group.joined;
        group.tokens.into_iter().map(move |token| {
            let compound = joined.take().map(|joined| Lexeme::Exact(joined.text));
            let parts = token.parts.into_iter().map(Lexeme::Part);
            let mut stored: Vec<String> = Vec::new();
            for lexeme in std::iter::once(Lexeme::Exact(token.text))
                .chain(parts)
                .chain(compound)
            {
                for lexeme in [Some(&lexeme), lexeme.stem().as_ref()]
                    .into_iter()
                    .flatten()
                {
                    let lexeme = lexeme.stored();
                    if !stored.contains(&lexeme) {
                        stored.push(lexeme);
                    }
                }
            }
            stored
        })
    })
}

/// The words of a title, for matching it without an index.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TitleWords {
    pub words: Vec<TitleWord>,
    /// The compounds among them, each in one word: `wifi` for `Wi-Fi`.
    pub joined: Vec<JoinedWords>,
}

/// A word of a title, or a pair of characters in scripts without spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TitleWord(Token);

/// Neighbouring words of a title, written as one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JoinedWords {
    pub text: String,
    /// Which of [`TitleWords::words`] it is made of.
    pub words: Range<usize>,
}

impl TitleWord {
    /// The word, folded.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0.text
    }

    /// The bytes of the title to highlight when `wanted`, the word or its beginning, was looked
    /// for.
    #[must_use]
    pub fn range_of(&self, wanted: &str) -> Range<usize> {
        self.0.range_of(wanted)
    }
}

/// Splits and folds a title the way pages and queries are.
#[must_use]
pub fn title_words(title: &str) -> TitleWords {
    let mut found = TitleWords::default();
    for group in groups(title) {
        let start = found.words.len();
        found.words.extend(group.tokens.into_iter().map(TitleWord));
        found.joined.extend(group.joined.map(|joined| JoinedWords {
            text: joined.text,
            words: start..found.words.len(),
        }));
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positions_go_on_from_the_title_to_the_text() {
        let block = |kind, text| Block { kind, text };
        let body = [
            block(BlockKind::Heading, "Wi-Fi"),
            block(BlockKind::Text, " … "),
            block(BlockKind::Text, "東京 runs"),
        ];
        let tokens: Vec<_> = page_tokens("Running shoes", ["Boots"], body).collect();
        let shown: Vec<_> = tokens
            .iter()
            .map(|token| (token.position, token.lexeme.as_str(), token.place))
            .collect();
        assert_eq!(
            shown,
            [
                (1, "running", Place::Title),
                (1, "~run", Place::Title),
                (2, "shoes", Place::Title),
                (2, "~shoe", Place::Title),
                (4, "boots", Place::Name),
                (4, "~boot", Place::Name),
                (6, "wi", Place::Heading),
                (6, "wifi", Place::Heading),
                (7, "fi", Place::Heading),
                (9, "東京", Place::Text),
                (10, "京", Place::Text),
                (11, "runs", Place::Text),
                (11, "~run", Place::Text),
            ]
        );
    }

    #[test]
    fn a_word_is_found_however_far_into_a_page() {
        let text = format!("{}last", "word ".repeat(150_000));
        let block = Block {
            kind: BlockKind::Text,
            text: &text,
        };
        let last = page_tokens("", [], [block]).find(|token| token.lexeme == "last");
        assert_eq!(last.map(|token| token.position), Some(150_001));
    }

    #[test]
    fn titles_are_split_and_folded_like_pages() {
        let words = title_words("Größe: Wi-Fi 10.0.0.1, 東京都");
        let texts: Vec<_> = words.words.iter().map(TitleWord::text).collect();
        assert_eq!(
            texts,
            [
                "grosse", "wi", "fi", "10", "0", "0", "1", "東京", "京都", "都"
            ]
        );
        let joined: Vec<_> = words
            .joined
            .iter()
            .map(|joined| (joined.text.as_str(), joined.words.clone()))
            .collect();
        assert_eq!(joined, [("wifi", 1..3), ("10.0.0.1", 3..7)]);
    }

    #[test]
    fn one_character_of_a_pair_can_be_highlighted() {
        let title = "Zu 東京";
        let words = title_words(title);
        let highlighted = |at: usize, wanted| &title[words.words[at].range_of(wanted)];
        assert_eq!(highlighted(0, "z"), "Zu");
        assert_eq!(highlighted(1, "東"), "東");
        assert_eq!(highlighted(1, "東京"), "東京");
        assert_eq!(highlighted(2, "京"), "京");
    }
}
