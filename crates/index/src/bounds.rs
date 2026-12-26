//! How much of one page is indexed.
//!
//! Nobody writes a page that long by hand. But somebody may paste a log file with a hundred thousand
//! different numbers, and then every search of everybody who can read it would have to do with that.

use std::collections::HashMap;

use zettel_text::{Block, PageToken, is_word_token};

/// The most text that is read, in bytes: about a thousand pages of a book.
const TEXT: usize = 2 << 20;
/// The most different words. A long novel has fifteen thousand.
const OWN_WORDS: usize = 50_000;
/// The most places of one word.
const PLACES: usize = 20_000;

/// How much of a page can be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Coverage {
    Whole,
    /// It is too long, or has too many different words. What comes first is found.
    InPart,
}

/// The parts of a body that are read.
pub(crate) fn within<'a>(body: &[Block<'a>]) -> (Vec<Block<'a>>, Coverage) {
    let mut room = TEXT;
    let mut coverage = Coverage::Whole;
    let mut read = Vec::new();
    for block in body {
        let end = block.text.floor_char_boundary(room);
        let text = block.text.get(..end).unwrap_or_default();
        if text.len() < block.text.len() {
            coverage = Coverage::InPart;
        }
        room -= text.len();
        read.push(Block { text, ..*block });
    }
    (read, coverage)
}

/// Counts the words of one page.
#[derive(Debug)]
pub(crate) struct Counted {
    times: HashMap<String, usize>,
    own_words: usize,
    pub(crate) coverage: Coverage,
}

impl Counted {
    pub(crate) fn new(coverage: Coverage) -> Self {
        Self {
            times: HashMap::new(),
            own_words: 0,
            coverage,
        }
    }

    /// Counts a token, and says whether it is indexed. The first ones always are, so the title is.
    pub(crate) fn takes(&mut self, token: &PageToken) -> bool {
        let is_word = is_word_token(&token.lexeme);
        if let Some(times) = self.times.get_mut(&token.lexeme) {
            if *times == PLACES {
                self.coverage = Coverage::InPart;
                return false;
            }
            *times += 1;
            return true;
        }
        if self.own_words == OWN_WORDS {
            self.coverage = Coverage::InPart;
            return false;
        }
        self.own_words += usize::from(is_word);
        self.times.insert(token.lexeme.clone(), 1);
        true
    }

    /// Each token with how often it was taken.
    pub(crate) fn times(&self) -> impl Iterator<Item = (&str, usize)> {
        self.times
            .iter()
            .map(|(token, times)| (token.as_str(), *times))
    }
}

#[cfg(test)]
mod tests {
    use zettel_text::{BlockKind, page_tokens};

    use super::*;

    fn covered(texts: &[&str]) -> (Counted, Vec<String>) {
        let body: Vec<Block<'_>> = texts
            .iter()
            .map(|text| Block {
                kind: BlockKind::Text,
                text,
            })
            .collect();
        let (body, coverage) = within(&body);
        let mut counted = Counted::new(coverage);
        let tokens = page_tokens("Title", [], body);
        let taken = tokens.filter(|token| counted.takes(token));
        let taken = taken.map(|token| token.lexeme).collect();
        (counted, taken)
    }

    #[test]
    fn a_page_that_somebody_writes_is_whole() {
        let words: String = (0..OWN_WORDS / 2)
            .map(|word| format!("{word} of "))
            .collect();
        let (counted, taken) = covered(&["one", &words, "last"]);
        assert_eq!(counted.coverage, Coverage::InPart, "\"of\" too often");
        assert_eq!(taken.last().map(String::as_str), Some("last"));
        let words: String = (0..PLACES - 1).map(|word| format!("{word} of ")).collect();
        let (counted, taken) = covered(&[&words, "last of"]);
        assert_eq!(counted.coverage, Coverage::Whole);
        assert!(
            counted
                .times()
                .any(|(token, times)| (token, times) == ("of", PLACES))
        );
        assert_eq!(taken.last().map(String::as_str), Some("of"));
    }

    #[test]
    fn of_a_page_that_is_too_much_the_beginning_is_indexed() {
        let numbers: String = (0..OWN_WORDS).map(|word| format!("{word} ")).collect();
        let (counted, taken) = covered(&[&numbers, "7 last"]);
        assert_eq!(counted.coverage, Coverage::InPart);
        // The title is a word too. Of what is new nothing is taken any more.
        let count = taken.len();
        assert!((OWN_WORDS..OWN_WORDS + 3).contains(&count), "{count}");
        assert_eq!(taken.last().map(String::as_str), Some("7"));

        let long = "é".repeat(TEXT / 2 - 1);
        let (counted, _) = covered(&["x", &long, "last"]);
        assert_eq!(counted.coverage, Coverage::InPart);
        let body = [Block {
            kind: BlockKind::Text,
            text: &long,
        }; 2];
        let (body, _) = within(&body);
        assert_eq!(
            body.iter().map(|block| block.text.len()).sum::<usize>(),
            TEXT
        );
    }
}
