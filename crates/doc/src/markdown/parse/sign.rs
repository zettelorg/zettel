//! Paragraphs that stand for a block: by their source, where a text that says the same has its backslashes.

use std::collections::HashSet;
use std::ops::Range;

use pulldown_cmark::{Event, Tag, TagEnd};
use zettel_api::{BlockContent, CodeLanguage, LongLines};

use super::super::CONTENTS;
use super::super::formula::MATH;
use super::{Builder, Container, Reading};
use crate::blocks::clean;

/// What the parser has said of the paragraph that is open.
#[derive(Default)]
pub(super) struct Heard {
    /// Where something in it begins, from top to bottom.
    starts: Vec<usize>,
    /// Code and HTML, which the parser gives as one thing, over however many lines.
    wholes: Vec<Range<usize>>,
    /// The names of the addresses that its links were the first to use.
    used: Vec<String>,
    has_link: bool,
}

impl Heard {
    /// Takes the names that a link uses out of `definitions`.
    pub(super) fn hear(
        &mut self,
        event: &Event<'_>,
        source: &Range<usize>,
        definitions: &mut HashSet<String>,
    ) {
        if let Event::Start(Tag::Paragraph) = event {
            *self = Self::default();
        }
        if let Event::Start(Tag::Link { id, .. } | Tag::Image { id, .. }) = event {
            self.has_link = true;
            self.used.extend(definitions.take(&id.to_lowercase()));
        }
        if let Event::Code(_) | Event::InlineHtml(_) = event {
            self.wholes.push(source.clone());
        }
        // What ends says once more where it began.
        if self.starts.last().is_none_or(|last| *last < source.start) {
            self.starts.push(source.start);
        }
    }

    /// Where the parser says that the text of a line begins, counted from the beginning of the line. `None` if the line
    /// begins in the middle of something.
    fn text_in(&self, line: &Range<usize>) -> Option<usize> {
        let before = self.wholes.partition_point(|one| one.start < line.start);
        let last = before.checked_sub(1).and_then(|last| self.wholes.get(last));
        if last.is_some_and(|whole| whole.end > line.start) {
            return None;
        }
        let next = self.starts.partition_point(|start| *start < line.start);
        let start = self.starts.get(next).filter(|start| **start < line.end)?;
        start.checked_sub(line.start)
    }
}

impl Builder<'_> {
    /// The block that a paragraph is a sign for. Right behind the sign of an item or a quote it is the text of that.
    pub(super) fn sign(&mut self, tag: TagEnd, source: &Range<usize>) -> Option<BlockContent> {
        if tag != TagEnd::Paragraph || self.waiting.is_some() || !self.has_ids {
            return None;
        }
        let paragraph = self.markdown.get(source.clone())?;
        // With an address for that name it is a link.
        if !self.paragraph.has_link && is_contents(paragraph) {
            return Some(BlockContent::Contents);
        }
        // A comment has none, and in a line its signs are text as well.
        if matches!(self.state.reading(), Reading::Remark(_)) {
            return None;
        }
        let formula = self.formula(paragraph, source.start)?;
        // What looked like links is a part of it, and nothing has used their addresses.
        self.definitions.extend(self.paragraph.used.drain(..));
        Some(BlockContent::Code {
            language: CodeLanguage::try_from(MATH.to_owned()).ok(),
            long_lines: LongLines::default(),
            text: formula,
        })
    }

    /// The source of a formula, for a paragraph that is one and begins at `start`.
    fn formula(&self, paragraph: &str, start: usize) -> Option<String> {
        let inner = paragraph.trim().strip_prefix("$$")?.strip_suffix("$$")?;
        if inner.trim().is_empty() || inner.contains("$$") {
            return None;
        }
        // A toggle is written around its lines. Everything else has its signs in each of them.
        let is_flat = (self.containers.iter())
            .all(|container| matches!(container, Container::Host { is_toggle: true }));
        let lines = match is_flat {
            true => paragraph.to_owned(),
            false => self.lines_of(paragraph, start),
        };
        let formula = lines.trim().strip_prefix("$$")?.strip_suffix("$$")?;
        Some(clean(formula.trim_matches('\n')).into_owned())
    }

    /// The lines of a paragraph without what the lists and quotes around it have before each.
    fn lines_of(&self, paragraph: &str, start: usize) -> String {
        let mut at = start;
        let lines = paragraph.split_inclusive('\n').map(|line| {
            let source = at..at + line.len();
            at = source.end;
            if source.start == start {
                return line;
            }
            let text = self.paragraph.text_in(&source);
            text.and_then(|text| behind_signs(line, text, self.quotes()))
                .unwrap_or_else(|| without_signs(line, self.quotes()))
        });
        lines.collect()
    }

    /// How many quotes are around the next block. Each item of a list is a host as well.
    fn quotes(&self) -> usize {
        let is_quote =
            |container: &&Container| matches!(container, Container::Host { is_toggle: false });
        let is_list = |container: &&Container| matches!(container, Container::List { .. });
        let hosts = self.containers.iter().filter(is_quote).count();
        hosts.saturating_sub(self.containers.iter().filter(is_list).count())
    }
}

/// A list of the headings is one of these words, alone.
fn is_contents(paragraph: &str) -> bool {
    let written = paragraph.trim();
    written.eq_ignore_ascii_case(CONTENTS) || written == "[[_TOC_]]"
}

/// The line from `text` on, if nothing but signs of that many quotes is before it. A backslash there belongs to the text.
fn behind_signs(line: &str, text: usize, quotes: usize) -> Option<&str> {
    let before = line.get(..text)?;
    let signs = before.strip_suffix('\\').unwrap_or(before);
    let are_signs = signs.chars().all(|c| matches!(c, ' ' | '\t' | '>'));
    let is_right = are_signs && signs.matches('>').count() <= quotes;
    is_right.then(|| line.get(signs.len()..)).flatten()
}

/// For a line that begins in the middle of something, such as code: no more signs than there are quotes.
fn without_signs(line: &str, quotes: usize) -> &str {
    let mut rest = line.trim_start_matches([' ', '\t']);
    for _ in 0..quotes {
        let Some(behind) = rest.strip_prefix('>') else {
            break;
        };
        rest = behind.trim_start_matches([' ', '\t']);
    }
    rest
}
