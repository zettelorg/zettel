//! The part of a page that a snippet is made from.

use std::ops::Range;

use super::snippet::Edge;
use super::tsvector::Block;

/// How much of a page is read for a snippet, in bytes. It bounds the cost of a result whatever the
/// size of its page: 64 KB are about 10,000 words.
pub(super) const MAX_BYTES: usize = 64 * 1024;
/// How far a cut may move to fall between words.
const MAX_SHIFT: usize = 256;

/// Up to [`MAX_BYTES`] of a page, with its blocks on lines of their own.
#[derive(Debug)]
pub(super) struct Excerpt {
    pub(super) text: String,
    blocks: Vec<Range<usize>>,
    /// Whether text was left out before and after.
    pub(super) start: Edge,
    pub(super) end: Edge,
}

impl Excerpt {
    /// Reads from `from`, an offset as [`offsets`] counts them.
    pub(super) fn read(blocks: &[Block<'_>], from: usize) -> Self {
        let mut excerpt = Self {
            text: String::new(),
            blocks: Vec::new(),
            start: Edge::Complete,
            end: Edge::Complete,
        };
        for (offset, text) in offsets(blocks) {
            let (before, rest) = text.split_at(cut_start(text, from.saturating_sub(offset)));
            let room = MAX_BYTES.saturating_sub(excerpt.text.len());
            let (read, after) = rest.split_at(cut_end(rest, room));
            excerpt.start = excerpt.start.max(Edge::of(before));
            excerpt.push(read);
            excerpt.end = Edge::of(after);
            if excerpt.end == Edge::Elided {
                break;
            }
        }
        excerpt
    }

    fn push(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        let start = self.text.len();
        self.text.push_str(text);
        self.blocks.push(start..self.text.len());
    }

    /// The text of each block and its offset in `text`.
    pub(super) fn blocks(&self) -> impl Iterator<Item = (usize, &str)> {
        self.blocks
            .iter()
            .map(|range| (range.start, &self.text[range.clone()]))
    }
}

/// The text of each block with its offset in the page, counting one byte between blocks.
pub(super) fn offsets<'a>(blocks: &[Block<'a>]) -> impl Iterator<Item = (usize, &'a str)> {
    blocks.iter().scan(0, |next, block| {
        let offset = *next;
        *next += block.text.len() + 1;
        Some((offset, block.text))
    })
}

/// A place to start reading at or after `at`, between words if one is near.
fn cut_start(text: &str, at: usize) -> usize {
    if at == 0 || at >= text.len() {
        return at.min(text.len());
    }
    let at = text.ceil_char_boundary(at);
    let near = &text[at..text.floor_char_boundary(at + MAX_SHIFT).max(at)];
    at + near.find(char::is_whitespace).unwrap_or(0)
}

/// A place to stop reading at or before `at`, between words if one is near.
pub(super) fn cut_end(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    let at = text.floor_char_boundary(at);
    let near = text.floor_char_boundary(at.saturating_sub(MAX_SHIFT));
    text[near..at]
        .rfind(char::is_whitespace)
        .map_or(at, |space| near + space)
}
