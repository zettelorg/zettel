//! The text shown under a search result.

use std::ops::{ControlFlow, Range};

use super::block::Block;
use super::excerpt::Excerpt;
use super::matcher::{Match, Matcher};
use super::query::SearchQuery;
use super::window::{Densest, Search, widen};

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

/// A piece of a page, as written.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snippet {
    /// The text, cut where highlights begin and end. Blocks of the page are on separate lines.
    pub segments: Vec<Segment>,
    pub start: Edge,
    pub end: Edge,
    /// The heading that what was found stands under, if there is one.
    pub heading: Option<String>,
}

/// Whether a snippet reaches the edge of the page's text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Edge {
    Complete,
    /// Text was left out here. Show an ellipsis.
    Elided,
}

impl Edge {
    pub(super) fn of(left_out: &str) -> Self {
        if left_out.trim().is_empty() {
            Self::Complete
        } else {
            Self::Elided
        }
    }
}

/// A stretch of text with one appearance. Never empty.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Segment {
    pub text: String,
    pub emphasis: Emphasis,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Emphasis {
    Plain,
    Highlighted,
}

/// A whole title, with what `query` matches in it highlighted.
#[must_use]
pub fn highlight_title(title: &str, query: &SearchQuery) -> Vec<Segment> {
    let mut found = Vec::new();
    Matcher::new(&query.required).scan([(0, false, title)], |_, matches| {
        found.extend_from_slice(matches);
        ControlFlow::Continue(())
    });
    segments(title, 0..title.len(), found)
}

/// Picks a part of a page's body to show for `query`: the first one with all its words, or else the
/// one with the most different words. If nothing matches, for example because only the title did,
/// that is the beginning.
///
/// Only the first 64 KB of the body are read, so the cost of a result is bounded.
#[must_use]
pub fn build_snippet(body: &[Block<'_>], query: &SearchQuery, width: SnippetWidth) -> Snippet {
    let SnippetWidth(width) = width;
    let excerpt = Excerpt::read(body);

    let text = excerpt.text.as_str();
    let mut densest = Densest::new(text, query.required.len(), width);
    let mut found: Vec<Match> = Vec::new();
    // Set once every phrase was found close together.
    let mut stop_at: Option<usize> = None;
    Matcher::new(&query.required).scan(excerpt.blocks(), |at, matches| {
        if stop_at.is_some_and(|stop_at| at >= stop_at) {
            return ControlFlow::Break(());
        }
        for new in matches {
            if stop_at.is_none() && densest.push(new) == Search::Complete {
                // Whatever else the snippet will show is this close.
                stop_at = Some(new.range.end + width * char::MAX_LEN_UTF8);
            }
        }
        found.extend_from_slice(matches);
        ControlFlow::Continue(())
    });
    let window = widen(text, densest.core(), width);
    Snippet {
        heading: excerpt.heading_at(densest.core().start).map(str::to_owned),
        start: Edge::of(&text[..window.start]),
        end: excerpt.end.max(Edge::of(&text[window.end..])),
        segments: segments(text, window, found),
    }
}

/// The beginning of a part of a page, with nothing in it highlighted.
#[must_use]
pub fn beginning(body: &[Block<'_>], width: SnippetWidth) -> Snippet {
    let SnippetWidth(width) = width;
    let excerpt = Excerpt::read(body);
    let text = excerpt.text.as_str();
    let window = widen(text, 0..0, width);
    Snippet {
        heading: None,
        start: Edge::Complete,
        end: excerpt.end.max(Edge::of(&text[window.end..])),
        segments: segments(text, window, Vec::new()),
    }
}

/// Cuts the bytes `shown` of `text` at the matches. Matches that overlap or touch become one
/// highlight.
fn segments(text: &str, shown: Range<usize>, mut found: Vec<Match>) -> Vec<Segment> {
    found.sort_by_key(|found| found.range.start);
    let mut segments: Vec<Segment> = Vec::new();
    let mut at = shown.start;
    let mut push = |range: Range<usize>, emphasis: Emphasis| {
        let text = &text[range];
        match segments.last_mut() {
            _ if text.is_empty() => {}
            Some(last) if last.emphasis == emphasis => last.text.push_str(text),
            _ => segments.push(Segment {
                text: text.to_owned(),
                emphasis,
            }),
        }
    };
    for Match { range, .. } in found {
        let start = range.start.clamp(at, shown.end);
        let end = range.end.clamp(start, shown.end);
        push(at..start, Emphasis::Plain);
        push(start..end, Emphasis::Highlighted);
        at = end;
    }
    push(at..shown.end, Emphasis::Plain);
    segments
}

#[cfg(test)]
#[path = "snippet_tests.rs"]
mod tests;
