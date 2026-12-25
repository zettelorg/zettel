//! Choosing which part of a text to show.

use std::collections::VecDeque;
use std::ops::Range;

use unicode_segmentation::GraphemeCursor;

use super::matcher::Match;

/// Looks for the stretch of at most `width` characters that has the most different phrases, then
/// the most matches, then comes first.
pub(super) struct Densest<'t> {
    text: &'t str,
    width: usize,
    /// How often each phrase occurs in `window`.
    occurrences: Vec<usize>,
    window: VecDeque<Placed>,
    ruler: Ruler<'t>,
    best: Score,
    core: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
struct Score {
    different: usize,
    matches: usize,
}

struct Placed {
    found: Match,
    /// Characters before the match.
    at: usize,
}

/// Whether a stretch with every phrase was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Search {
    Open,
    Complete,
}

impl<'t> Densest<'t> {
    pub(super) fn new(text: &'t str, phrases: usize, width: usize) -> Self {
        Self {
            text,
            width,
            occurrences: vec![0; phrases],
            window: VecDeque::new(),
            ruler: Ruler {
                text,
                bytes: 0,
                characters: 0,
            },
            best: Score::default(),
            core: 0..0,
        }
    }

    /// Takes the next match, in the order of the text.
    pub(super) fn push(&mut self, found: &Match) -> Search {
        let at = self.ruler.characters_before(found.range.start);
        let end = at + count_chars(&self.text[found.range.clone()]);
        while self
            .window
            .pop_front_if(|first| end.saturating_sub(first.at) > self.width)
            .is_some()
        {}
        self.window.push_back(Placed {
            found: found.clone(),
            at,
        });
        let score = self.score();
        if score > self.best {
            self.best = score;
            let ranges = || self.window.iter().map(|placed| &placed.found.range);
            let start = ranges().map(|range| range.start).min();
            let end = ranges().map(|range| range.end).max();
            self.core = start.unwrap_or(0)..end.unwrap_or(0);
        }
        if self.best.different == self.occurrences.len() {
            Search::Complete
        } else {
            Search::Open
        }
    }

    fn score(&mut self) -> Score {
        self.occurrences.fill(0);
        for placed in &self.window {
            if let Some(count) = self.occurrences.get_mut(placed.found.phrase) {
                *count += 1;
            }
        }
        Score {
            different: self.occurrences.iter().filter(|count| **count > 0).count(),
            matches: self.window.len(),
        }
    }

    /// The bytes from the first to the last match of the best stretch.
    pub(super) fn core(&self) -> Range<usize> {
        self.core.clone()
    }
}

/// Counts the characters before an offset, starting from the last one asked for.
struct Ruler<'t> {
    text: &'t str,
    bytes: usize,
    characters: usize,
}

impl Ruler<'_> {
    fn characters_before(&mut self, offset: usize) -> usize {
        if offset >= self.bytes {
            self.characters += count_chars(&self.text[self.bytes..offset]);
        } else {
            self.characters -= count_chars(&self.text[offset..self.bytes]);
        }
        self.bytes = offset;
        self.characters
    }
}

/// Adds context around `core`, up to `width` characters in all, and cuts between words if there
/// is a space to cut at.
pub(super) fn widen(text: &str, core: Range<usize>, width: usize) -> Range<usize> {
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
