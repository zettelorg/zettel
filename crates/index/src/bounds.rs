//! How much of one page is indexed.
//!
//! Nobody writes a page that long by hand. But somebody may paste a log file with a million different
//! numbers, and then every search of everybody who can read it would have to do with that, and adding it
//! would take hundreds of megabytes.

use std::collections::HashMap;

use zettel_text::{Block, PageToken, SEARCHED_TEXT, is_unspaced, is_word_token};

/// The most different words. A long novel has fifteen thousand, and a list of twenty thousand contacts with a
/// number and an address for each a hundred thousand.
const OWN_WORDS: usize = 200_000;
/// The most places of one word. A page with more is still found by that word. Only where it stands further
/// down is not known, for words in quotes and for how near words are to each other.
const PLACES: usize = 20_000;

/// How much of a page can be found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Coverage {
    Whole,
    /// It is too long, or has too many different words. What comes first is found, and of what people say about it the
    /// newest.
    InPart,
}

impl Coverage {
    /// That of two things together.
    pub(crate) const fn and(self, other: Self) -> Self {
        match self {
            Self::Whole => other,
            Self::InPart => Self::InPart,
        }
    }
}

/// The parts of a body that are read: all of it, or what comes before the first word for which there is no
/// room. And the room that is left.
pub(crate) fn within<'a>(body: &[Block<'a>]) -> (Vec<Block<'a>>, Coverage, usize) {
    let mut room = SEARCHED_TEXT;
    let mut read = Vec::new();
    for block in body {
        if block.text.len() > room {
            let text = cut(block.text, room);
            read.push(Block { text, ..*block });
            return (read, Coverage::InPart, 0);
        }
        room -= block.text.len();
        read.push(*block);
    }
    (read, Coverage::Whole, room)
}

/// The comments that have room, from the last one on. No part of one is read.
pub(crate) fn last_within<'c, 'a>(
    comments: &'c [&'a str],
    mut room: usize,
) -> (&'c [&'a str], Coverage) {
    for (at, text) in comments.iter().enumerate().rev() {
        let Some(left) = room.checked_sub(text.len()) else {
            return (comments.get(at + 1..).unwrap_or_default(), Coverage::InPart);
        };
        room = left;
    }
    (comments, Coverage::Whole)
}

/// The beginning of a text, at most so many bytes, without a word that would be cut in two. Where nobody
/// writes spaces, any character can be the last.
fn cut(text: &str, most: usize) -> &str {
    let start = text.get(..text.floor_char_boundary(most)).unwrap_or(text);
    let rest = text.get(start.len()..).unwrap_or_default();
    if rest.is_empty() || rest.starts_with(char::is_whitespace) || is_unspaced(rest) {
        return start;
    }
    let ends_word = |c: char| c.is_whitespace() || is_unspaced(c.encode_utf8(&mut [0; 4]));
    let end = start
        .rfind(ends_word)
        .map(|at| start.ceil_char_boundary(at + 1));
    start.get(..end.unwrap_or_default()).unwrap_or_default()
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
        let (body, coverage, _) = within(&body);
        let mut counted = Counted::new(coverage);
        let tokens = page_tokens("Title", [], body);
        let taken = tokens.filter(|token| counted.takes(token));
        let taken = taken.map(|token| token.lexeme).collect();
        (counted, taken)
    }

    #[test]
    fn a_word_that_comes_very_often_does_not_make_a_page_too_long() {
        let words: String = (0..PLACES + 9).map(|word| format!("{word} of ")).collect();
        let (counted, taken) = covered(&["one", &words, "last of"]);
        assert_eq!(counted.coverage, Coverage::Whole);
        assert!(
            counted
                .times()
                .any(|(token, times)| (token, times) == ("of", PLACES))
        );
        assert_eq!(taken.last().map(String::as_str), Some("last"));
    }

    #[test]
    fn a_page_of_many_thousand_blocks_is_whole() {
        // Each with a number and an address of its own, and 130 bytes long.
        let line = |number: u32| {
            let other =
                "and what else there is to say about somebody whom one met at a fair in spring";
            format!(
                "Lea Brandt{number} 0761 {} lea.{number}@example.org {other}",
                100_000 + number * 37
            )
        };
        let lines: Vec<String> = (0..20_000).map(line).collect();
        let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
        let (counted, _) = covered(&lines);
        assert_eq!(counted.coverage, Coverage::Whole, "{}", counted.own_words);
        assert!(counted.own_words > 60_000);
    }

    #[test]
    fn of_too_many_words_the_first_ones_are_indexed() {
        let numbers: String = (0..OWN_WORDS).map(|word| format!("{word} ")).collect();
        let (counted, taken) = covered(&[&numbers, "7 last"]);
        assert_eq!(counted.coverage, Coverage::InPart);
        // The title is a word too. Of what is new nothing is taken any more.
        let count = taken.len();
        assert!((OWN_WORDS..OWN_WORDS + 3).contains(&count), "{count}");
        assert_eq!(taken.last().map(String::as_str), Some("7"));
    }

    #[test]
    fn a_long_text_is_cut_between_words() {
        for (text, most, expected) in [
            ("one two", 9, "one two"),
            ("one two", 7, "one two"),
            ("one two", 6, "one "),
            ("one two", 4, "one "),
            ("one two", 3, "one"),
            ("one two", 2, ""),
            ("été neige", 7, "été "),
            ("été", 1, ""),
            // Three bytes each.
            ("東京都の会議", 10, "東京都"),
            ("東京都 budget", 14, "東京都 "),
            ("東京都budget", 12, "東京都"),
        ] {
            assert_eq!(cut(text, most), expected, "{text} {most}");
        }
        let long = "é".repeat(SEARCHED_TEXT / 2 - 3);
        let texts = ["x", &long, "a unbelievable", "last"].map(|text| Block {
            kind: BlockKind::Text,
            text,
        });
        let (body, coverage, _) = within(&texts);
        let read: Vec<&str> = body.iter().map(|block| block.text).collect();
        assert_eq!(coverage, Coverage::InPart);
        assert_eq!(read[2..], ["a "], "and nothing of what comes later");
        let (all, coverage, _) = within(&texts[..2]);
        assert_eq!((all.len(), coverage), (2, Coverage::Whole));
    }
}
