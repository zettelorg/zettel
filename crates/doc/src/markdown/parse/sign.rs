//! Paragraphs that stand for a block: by their source, where a text that says the same has its backslashes.

use std::ops::Range;

use pulldown_cmark::TagEnd;
use zettel_api::{BlockContent, CodeLanguage, LongLines};

use super::super::CONTENTS;
use super::super::formula::MATH;
use super::{Builder, Container, Reading};
use crate::blocks::clean;

impl Builder<'_> {
    /// The block that a paragraph is a sign for. Right behind the sign of an item or a quote it is the text of that.
    pub(super) fn sign(&self, tag: TagEnd, source: &Range<usize>) -> Option<BlockContent> {
        if tag != TagEnd::Paragraph || self.waiting.is_some() || !self.has_ids {
            return None;
        }
        let paragraph = self.markdown.get(source.clone())?;
        // A toggle is written around its lines. Everything else has its signs in each of them.
        let is_flat = (self.containers.iter())
            .all(|container| matches!(container, Container::Host { is_toggle: true }));
        contents(paragraph).or_else(|| match self.state.reading() {
            Reading::Page => formula(paragraph, is_flat),
            // A comment has none, and in a line its signs are text as well.
            Reading::Remark(_) => None,
        })
    }
}

/// The list of the headings.
fn contents(paragraph: &str) -> Option<BlockContent> {
    let written = paragraph.trim();
    let is_list = written.eq_ignore_ascii_case(CONTENTS) || written == "[[_TOC_]]";
    is_list.then_some(BlockContent::Contents)
}

/// A formula. `is_flat` says that the paragraph is in no list and in no quote: there each further line of its source begins
/// with the signs of that. No line of a paragraph begins with one of its own, or it would begin a quote.
fn formula(paragraph: &str, is_flat: bool) -> Option<BlockContent> {
    let formula = paragraph.trim().strip_prefix("$$")?.strip_suffix("$$")?;
    let is_one = !formula.trim().is_empty() && !formula.contains("$$");
    let text = match is_flat {
        true => formula.to_owned(),
        false => (formula.lines().enumerate())
            .map(|(at, line)| match at {
                0 => line,
                _ => line.trim_start_matches([' ', '\t', '>']),
            })
            .collect::<Vec<_>>()
            .join("\n"),
    };
    is_one.then(|| BlockContent::Code {
        language: CodeLanguage::try_from(MATH.to_owned()).ok(),
        long_lines: LongLines::default(),
        text: clean(text.trim_matches('\n')).into_owned(),
    })
}
