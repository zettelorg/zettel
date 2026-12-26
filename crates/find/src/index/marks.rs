//! What to highlight in a title.

use std::ops::Range;

use zettel_text::title_words;

use crate::best::best;
use crate::title::Place;

/// A stretch of a title, counted in UTF-16 code units, as JavaScript does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Mark {
    pub start: u32,
    pub end: u32,
}

/// Where the words of an answer are in `title`.
pub(super) fn marks<'a>(title: &str, places: impl IntoIterator<Item = Place<'a>>) -> Vec<Mark> {
    let words = title_words(title).words;
    let places = places.into_iter();
    let ranges = places.filter_map(|place| Some(words.get(place.at)?.range_of(place.wanted)));
    let ranges: Vec<Range<usize>> = ranges.collect();
    let count = ranges.len();
    let mut joined: Vec<Range<usize>> = Vec::new();
    for range in best(ranges, count, |range| range.start) {
        match joined.last_mut() {
            Some(last) if range.start <= last.end => last.end = last.end.max(range.end),
            _ => joined.push(range),
        }
    }
    let count = |end: usize| {
        let units = title.get(..end).unwrap_or(title).encode_utf16().count();
        u32::try_from(units).unwrap_or(u32::MAX)
    };
    let mark = |range: Range<usize>| Mark {
        start: count(range.start),
        end: count(range.end),
    };
    joined.into_iter().map(mark).collect()
}
