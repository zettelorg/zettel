//! The part of a page that a snippet is made from.

use std::ops::Range;

use super::block::Block;
use super::snippet::Edge;

/// How much of a page is read for a snippet, in bytes. It bounds the cost of a result whatever the
/// size of its page: 64 KB are about 10,000 words.
const MAX_BYTES: usize = 64 * 1024;
/// How far a cut may move to fall between words.
const MAX_SHIFT: usize = 256;

/// Up to [`MAX_BYTES`] of a page, with its blocks on lines of their own.
#[derive(Debug)]
pub(super) struct Excerpt {
    pub(super) text: String,
    blocks: Vec<Range<usize>>,
    /// Whether text was left out after it.
    pub(super) end: Edge,
}

impl Excerpt {
    /// Reads from the beginning.
    pub(super) fn read(blocks: &[Block<'_>]) -> Self {
        let mut excerpt = Self {
            text: String::new(),
            blocks: Vec::new(),
            end: Edge::Complete,
        };
        for block in blocks {
            let room = MAX_BYTES.saturating_sub(excerpt.text.len());
            let (read, after) = block.text.split_at(cut_end(block.text, room));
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

/// A place to stop reading at or before `at`, between words if one is near.
fn cut_end(text: &str, at: usize) -> usize {
    if at >= text.len() {
        return text.len();
    }
    let at = text.floor_char_boundary(at);
    let near = text.floor_char_boundary(at.saturating_sub(MAX_SHIFT));
    text[near..at]
        .rfind(char::is_whitespace)
        .map_or(at, |space| near + space)
}
