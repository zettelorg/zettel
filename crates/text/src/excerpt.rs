//! The part of a page that a snippet is made from.

use std::ops::Range;

use super::block::{Block, BlockKind};
use super::snippet::Edge;
use super::token::has_words;

/// How much of a page is read for a snippet, in bytes. It bounds the cost of a result whatever the
/// size of its page: 64 KB are about 10,000 words.
const MAX_BYTES: usize = 64 * 1024;
/// How far a cut may move to fall between words.
const MAX_SHIFT: usize = 256;

/// Up to [`MAX_BYTES`] of a page, with its blocks on lines of their own.
#[derive(Debug)]
pub(super) struct Excerpt {
    pub(super) text: String,
    /// Each with whether a phrase may go on into it.
    blocks: Vec<(Range<usize>, bool)>,
    /// Where each heading begins, with its text.
    headings: Vec<(usize, String)>,
    /// Whether text was left out after it.
    pub(super) end: Edge,
}

impl Excerpt {
    /// Reads from the beginning.
    pub(super) fn read(blocks: &[Block<'_>]) -> Self {
        let mut excerpt = Self {
            text: String::new(),
            blocks: Vec::new(),
            headings: Vec::new(),
            end: Edge::Complete,
        };
        let mut before = None;
        for block in blocks {
            let room = MAX_BYTES.saturating_sub(excerpt.text.len());
            let (read, after) = block.text.split_at(cut_end(block.text, room));
            if !read.is_empty() {
                let goes_on = before.is_some_and(|before| block.kind.goes_on(before));
                // A block without a word is none.
                if has_words(read) {
                    before = Some(block.kind);
                }
                excerpt.push(read, goes_on);
                if block.kind == BlockKind::Heading {
                    let start = excerpt.text.len() - read.len();
                    excerpt.headings.push((start, read.to_owned()));
                }
            }
            excerpt.end = Edge::of(after);
            if excerpt.end == Edge::Elided {
                break;
            }
        }
        excerpt
    }

    fn push(&mut self, text: &str, goes_on: bool) {
        if !self.text.is_empty() {
            self.text.push('\n');
        }
        let start = self.text.len();
        self.text.push_str(text);
        self.blocks.push((start..self.text.len(), goes_on));
    }

    /// The heading that the text at an offset stands under.
    pub(super) fn heading_at(&self, at: usize) -> Option<&str> {
        let mut before = self.headings.iter().rev();
        let (_, heading) = before.find(|(start, _)| *start <= at)?;
        Some(heading)
    }

    /// The offset of each block in `text`, whether a phrase may go on into it, and its text.
    pub(super) fn blocks(&self) -> impl Iterator<Item = (usize, bool, &str)> {
        self.blocks
            .iter()
            .map(|(range, goes_on)| (range.start, *goes_on, &self.text[range.clone()]))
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
