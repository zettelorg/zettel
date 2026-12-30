//! The words of a page that each comment thread is about.

use std::collections::HashMap;

use zettel_api::{Block, CommentQuote, Inline, Mark, ThreadId};

use super::lines::lines;

/// A thread whose mark is on some words of a page, with those words.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkedWords {
    pub thread: ThreadId,
    /// The words that carry the mark, from the first on and at most as many as a quote has, on one line. Words
    /// that do not follow each other have a space between them.
    pub quote: CommentQuote,
}

/// Collects the words of one thread, as far as a quote goes.
#[derive(Debug, Default)]
struct Words {
    text: String,
    chars: usize,
    /// The piece of the page that the last of them came from.
    last: usize,
}

impl Words {
    fn add(&mut self, piece: usize, text: &str) {
        let follows = self.chars == 0 || piece == self.last + 1;
        self.last = piece;
        let gap = (!follows).then_some(' ');
        // A quote is one line, whatever a text holds.
        let one_line = text.chars().map(|c| if c.is_control() { ' ' } else { c });
        for c in gap.into_iter().chain(one_line) {
            if self.chars == CommentQuote::MAX_CHARS {
                return;
            }
            self.text.push(c);
            self.chars += 1;
        }
    }
}

/// Every thread whose mark is on text of these blocks, in the order in which the page first has them, each with
/// its words. It reads marks and asks nobody whether such a thread exists, or whether it is one of this page:
/// that is for whoever has the threads to say.
#[must_use]
pub fn marked(blocks: &[Block]) -> Vec<MarkedWords> {
    let mut order: Vec<ThreadId> = Vec::new();
    let mut words: HashMap<ThreadId, Words> = HashMap::new();
    let mut piece = 0;
    for line in blocks.iter().flat_map(|block| lines(&block.content)) {
        // Between two lines there is always something that is no text.
        piece += 1;
        for inline in line {
            piece += 1;
            let Inline::Text { text, marks } = inline else {
                continue;
            };
            for mark in marks {
                if let Mark::Comment { thread_id } = mark {
                    let of_thread = words.entry(*thread_id).or_insert_with(|| {
                        order.push(*thread_id);
                        Words::default()
                    });
                    of_thread.add(piece, text);
                }
            }
        }
    }
    let quoted = order.into_iter().filter_map(|thread| {
        let quote = CommentQuote::try_from(words.remove(&thread)?.text).ok()?;
        Some(MarkedWords { thread, quote })
    });
    quoted.collect()
}

#[cfg(test)]
mod tests {
    use zettel_api::BlockContent;

    use super::*;

    fn text(text: &str, threads: &[ThreadId]) -> Inline {
        let marks = threads.iter().map(|thread_id| Mark::Comment {
            thread_id: *thread_id,
        });
        Inline::Text {
            text: text.to_owned(),
            marks: marks.collect(),
        }
    }

    fn paragraph(text: Vec<Inline>) -> Block {
        Block::new(BlockContent::Paragraph { text })
    }

    fn quotes(blocks: &[Block]) -> Vec<(ThreadId, String)> {
        let found = marked(blocks).into_iter();
        found
            .map(|words| (words.thread, words.quote.as_str().to_owned()))
            .collect()
    }

    #[test]
    fn a_thread_has_the_words_that_carry_its_mark_wherever_they_are() {
        let (one, two) = (ThreadId::generate(), ThreadId::generate());
        let blocks = [
            paragraph(vec![
                text("We meet ", &[]),
                text("next ", &[one]),
                text("Tuesday", &[one, two]),
                text(" at ", &[]),
                text("noon", &[one]),
            ]),
            paragraph(vec![
                text("Bring", &[two]),
                Inline::LineBreak,
                text("soup", &[two]),
            ]),
        ];
        let expected = vec![
            (one, "next Tuesday noon".to_owned()),
            (two, "Tuesday Bring soup".to_owned()),
        ];
        assert_eq!(quotes(&blocks), expected);
        assert_eq!(quotes(&[paragraph(vec![text("none", &[])])]), Vec::new());
    }

    #[test]
    fn a_quote_is_one_line_of_at_most_its_length() {
        let thread = ThreadId::generate();
        let long = "x".repeat(CommentQuote::MAX_CHARS - 1);
        let blocks = [
            paragraph(vec![text(&long, &[thread])]),
            paragraph(vec![text("y\tz", &[thread])]),
        ];
        let expected = format!("{long} ");
        assert_eq!(quotes(&blocks), vec![(thread, expected)]);
        let odd = [paragraph(vec![text("a\nb\u{0}c", &[thread])])];
        assert_eq!(quotes(&odd), vec![(thread, "a b c".to_owned())]);
    }
}
