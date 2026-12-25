//! The text shown under a search result.

use std::ops::Range;

use unicode_segmentation::GraphemeCursor;

use super::query::{Phrase, SearchQuery};
use super::token::{Token, tokenize};

/// How long a snippet may get, in characters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SnippetWidth(usize);

impl SnippetWidth {
    pub const MIN: usize = 40;
    pub const MAX: usize = 1000;

    /// `characters`, brought into the range from [`Self::MIN`] to [`Self::MAX`].
    #[must_use]
    pub fn new(characters: usize) -> Self {
        Self(characters.clamp(Self::MIN, Self::MAX))
    }
}

impl Default for SnippetWidth {
    /// About two lines of a search dialog.
    fn default() -> Self {
        Self(200)
    }
}

/// A piece of a page, unchanged from the original text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet<'a> {
    pub text: &'a str,
    /// Byte ranges of `text` to highlight: sorted, not empty, and never touching. Offsets in a
    /// browser count UTF-16 units instead, so send [`Self::segments`] there.
    pub highlights: Vec<Range<usize>>,
    pub start: Edge,
    pub end: Edge,
}

/// Whether a snippet reaches the edge of the page's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Edge {
    Complete,
    /// Text was left out here. Show an ellipsis.
    Elided,
}

/// A stretch of a snippet with one appearance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment<'a> {
    pub text: &'a str,
    pub emphasis: Emphasis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Emphasis {
    Plain,
    Highlighted,
}

impl<'a> Snippet<'a> {
    /// The text cut at the highlights. Joined, the segments give `text` again.
    #[must_use]
    pub fn segments(&self) -> Vec<Segment<'a>> {
        let mut segments = Vec::with_capacity(self.highlights.len() * 2 + 1);
        let mut push = |range: Range<usize>, emphasis| {
            if !range.is_empty() {
                let text = &self.text[range];
                segments.push(Segment { text, emphasis });
            }
        };
        let mut at = 0;
        for highlight in &self.highlights {
            push(at..highlight.start, Emphasis::Plain);
            push(highlight.clone(), Emphasis::Highlighted);
            at = highlight.end;
        }
        push(at..self.text.len(), Emphasis::Plain);
        segments
    }
}

/// Everything in `text` that `query` matches, as sorted byte ranges that do not touch. For short
/// texts that are shown whole, such as titles.
#[must_use]
pub fn highlight(text: &str, query: &SearchQuery) -> Vec<Range<usize>> {
    merge(find_matches(text, query).into_iter().map(|m| m.range))
}

/// Picks the part of `text` that shows the most different words of `query`, then the most matches,
/// then comes first. If nothing matches, for example because only the title did, that is the
/// beginning of the text.
#[must_use]
pub fn build_snippet<'a>(text: &'a str, query: &SearchQuery, width: SnippetWidth) -> Snippet<'a> {
    let matches = find_matches(text, query);
    let core = densest(text, &matches, query.required.len(), width.0);
    let window = widen(text, core, width.0);
    let in_window = matches.into_iter().filter_map(|m| {
        let start = m.range.start.max(window.start);
        let end = m.range.end.min(window.end);
        (start < end).then(|| start - window.start..end - window.start)
    });
    Snippet {
        text: &text[window.clone()],
        highlights: merge(in_window),
        start: edge(&text[..window.start]),
        end: edge(&text[window.end..]),
    }
}

fn edge(left_out: &str) -> Edge {
    if left_out.trim().is_empty() {
        Edge::Complete
    } else {
        Edge::Elided
    }
}

/// One place where a required phrase occurs.
#[derive(Debug, Clone)]
struct Match {
    range: Range<usize>,
    /// Index of the phrase in the query.
    phrase: usize,
}

/// All matches, sorted by where they start.
fn find_matches(text: &str, query: &SearchQuery) -> Vec<Match> {
    let tokens: Vec<Token> = tokenize(text).collect();
    let mut matches = Vec::new();
    for first in 0..tokens.len() {
        for (phrase, wanted) in query.required.iter().enumerate() {
            if let Some(range) = match_at(&tokens[first..], wanted) {
                matches.push(Match { range, phrase });
            }
        }
    }
    matches
}

/// The bytes `phrase` covers if it occurs at the first of `tokens`.
fn match_at(tokens: &[Token], phrase: &Phrase) -> Option<Range<usize>> {
    let mut covered: Option<Range<usize>> = None;
    for step in &phrase.steps {
        let range = step.matched_range(tokens.get(step.offset)?)?;
        let start = covered.map_or(range.start, |covered| covered.start);
        covered = Some(start..range.end);
    }
    covered
}

/// Joins ranges that overlap or touch. `ranges` must be sorted by start.
fn merge(ranges: impl Iterator<Item = Range<usize>>) -> Vec<Range<usize>> {
    let mut merged: Vec<Range<usize>> = Vec::new();
    for range in ranges {
        match merged.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => merged.push(range),
        }
    }
    merged
}

/// The bytes from the first to the last match of the best group that fits in `width` characters.
fn densest(text: &str, matches: &[Match], phrases: usize, width: usize) -> Range<usize> {
    let mut group = Group {
        occurrences: vec![0; phrases],
        distinct: 0,
    };
    let mut best = (0, 0);
    let mut core = 0..0;
    let mut first = 0;
    // Characters from the first match of the group to the start of the current one.
    let mut span = 0;
    let mut previous_start = 0;
    for (index, current) in matches.iter().enumerate() {
        span += count_chars(&text[previous_start..current.range.start]);
        previous_start = current.range.start;
        group.add(current);
        let length = count_chars(&text[current.range.clone()]);
        while first < index && span + length > width {
            span -= count_chars(&text[matches[first].range.start..matches[first + 1].range.start]);
            group.remove(&matches[first]);
            first += 1;
        }
        let score = (group.distinct, index + 1 - first);
        if score > best {
            best = score;
            core = matches[first].range.start..current.range.end;
        }
    }
    core
}

/// How often each phrase occurs in the current group of matches.
struct Group {
    occurrences: Vec<usize>,
    distinct: usize,
}

impl Group {
    fn add(&mut self, m: &Match) {
        if let Some(count) = self.occurrences.get_mut(m.phrase) {
            self.distinct += usize::from(*count == 0);
            *count += 1;
        }
    }

    fn remove(&mut self, m: &Match) {
        if let Some(count) = self.occurrences.get_mut(m.phrase) {
            *count -= 1;
            self.distinct -= usize::from(*count == 0);
        }
    }
}

/// Adds context around `core`, up to `width` characters in all, and cuts between words if there
/// is a space to cut at.
fn widen(text: &str, core: Range<usize>, width: usize) -> Range<usize> {
    let core = core.start..forward(text, core.start, width).min(core.end);
    let spare = width - count_chars(&text[core.clone()]);
    // A third before the matches and the rest after. What one side cannot use goes to the other.
    let after_all = count_chars(&text[core.end..forward(text, core.end, spare)]);
    let before = (spare / 3).max(spare - after_all);
    let start = backward(text, core.start, before);
    let after = spare - count_chars(&text[start..core.start]);
    let end = forward(text, core.end, after);
    trim(
        text,
        snap_start(text, start, core.start)..snap_end(text, end, core.end),
    )
}

fn count_chars(text: &str) -> usize {
    text.chars().count()
}

/// The offset `count` characters after `from`, or the end.
fn forward(text: &str, from: usize, count: usize) -> usize {
    text[from..]
        .char_indices()
        .nth(count)
        .map_or(text.len(), |(offset, _)| from + offset)
}

/// The offset `count` characters before `from`, or the start.
fn backward(text: &str, from: usize, count: usize) -> usize {
    let Some(last) = count.checked_sub(1) else {
        return from;
    };
    text[..from]
        .char_indices()
        .rev()
        .nth(last)
        .map_or(0, |(offset, _)| offset)
}

/// Moves a cut before the matches forward to a word boundary, at most to `limit`.
fn snap_start(text: &str, start: usize, limit: usize) -> usize {
    let is_between_words = start == 0 || text[..start].ends_with(char::is_whitespace);
    if is_between_words {
        return start;
    }
    if let Some(space) = text[start..limit].find(char::is_whitespace) {
        return start + space;
    }
    let mut cursor = GraphemeCursor::new(start, text.len(), true);
    match cursor.is_boundary(text, 0) {
        Ok(true) | Err(_) => start,
        Ok(false) => match cursor.next_boundary(text, 0) {
            Ok(Some(boundary)) => boundary.min(limit),
            Ok(None) | Err(_) => limit,
        },
    }
}

/// Moves a cut after the matches back to a word boundary, at most to `limit`.
fn snap_end(text: &str, end: usize, limit: usize) -> usize {
    let is_between_words = end == text.len() || text[end..].starts_with(char::is_whitespace);
    if is_between_words {
        return end;
    }
    if let Some(space) = text[limit..end].rfind(char::is_whitespace) {
        return limit + space;
    }
    let mut cursor = GraphemeCursor::new(end, text.len(), true);
    match cursor.is_boundary(text, 0) {
        Ok(true) | Err(_) => end,
        Ok(false) => match cursor.prev_boundary(text, 0) {
            Ok(Some(boundary)) => boundary.max(limit),
            Ok(None) | Err(_) => limit,
        },
    }
}

/// Leaves out white space at both ends.
fn trim(text: &str, window: Range<usize>) -> Range<usize> {
    let shown = &text[window.clone()];
    let start = window.start + (shown.len() - shown.trim_start().len());
    start..start + shown.trim().len()
}

#[cfg(test)]
#[path = "snippet_tests.rs"]
mod tests;
