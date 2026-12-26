//! Clocks of several clients as sorted ranges.

use std::collections::BTreeMap;
use std::ops::Range;

use super::update::Id;

/// Clocks by client, sorted, in ranges that do not touch.
pub(super) type Ranges = BTreeMap<u64, Vec<Range<u64>>>;

/// Sorts ranges, and makes one of those that touch or overlap.
pub(super) fn union(ranges: impl IntoIterator<Item = (u64, Range<u64>)>) -> Ranges {
    let mut sorted: Vec<_> = ranges.into_iter().collect();
    sorted.sort_unstable_by_key(|(client, range)| (*client, range.start));
    let mut merged = Ranges::new();
    for (client, range) in sorted {
        let ranges = merged.entry(client).or_default();
        match ranges.last_mut() {
            Some(last) if last.end >= range.start => last.end = range.end.max(last.end),
            Some(_) | None => ranges.push(range),
        }
    }
    merged
}

pub(super) fn of(ranges: &Ranges, client: u64) -> &[Range<u64>] {
    ranges.get(&client).map(Vec::as_slice).unwrap_or_default()
}

pub(super) fn has(ranges: &Ranges, id: Id) -> bool {
    contains(of(ranges, id.client), id.clock)
}

/// Whether one of these sorted ranges has the clock.
pub(super) fn contains(ranges: &[Range<u64>], clock: u64) -> bool {
    let at = ranges.partition_point(|range| range.end <= clock);
    ranges.get(at).is_some_and(|range| range.start <= clock)
}

/// What sorted `ranges` have of these clocks.
pub(super) fn within(ranges: &[Range<u64>], clocks: &Range<u64>) -> Vec<Range<u64>> {
    let first = ranges.partition_point(|range| range.end <= clocks.start);
    let ranges = ranges.iter().skip(first);
    let ranges = ranges.take_while(|range| range.start < clocks.end);
    ranges
        .map(|range| range.start.max(clocks.start)..range.end.min(clocks.end))
        .collect()
}

/// Adds sorted clocks to sorted ranges. Returns those that were not there yet.
///
/// It goes through both once, so it makes no difference where in the ranges the new ones go.
pub(super) fn add(ranges: &mut Vec<Range<u64>>, clocks: &[Range<u64>]) -> Vec<Range<u64>> {
    let span = clocks.first().map_or(0, |first| first.start);
    let span = span..clocks.last().map_or(0, |last| last.end);
    let new = without(clocks, &within(ranges, &span));
    if !new.is_empty() {
        // Those that they touch become one with them.
        let first = ranges.partition_point(|range| range.end < span.start);
        let after = ranges.partition_point(|range| range.start <= span.end);
        let touched = ranges.get(first..after).unwrap_or_default();
        let mut merged: Vec<Range<u64>> = Vec::with_capacity(touched.len() + new.len());
        let (mut old, mut added) = (touched.iter().peekable(), new.iter().peekable());
        while let Some(next) = next_of(&mut old, &mut added) {
            match merged.last_mut() {
                Some(last) if last.end >= next.start => last.end = next.end.max(last.end),
                Some(_) | None => merged.push(next.clone()),
            }
        }
        ranges.splice(first..after, merged);
    }
    new
}

type Sorted<'a> = std::iter::Peekable<std::slice::Iter<'a, Range<u64>>>;

/// Whichever begins first.
fn next_of<'a>(one: &mut Sorted<'a>, other: &mut Sorted<'a>) -> Option<&'a Range<u64>> {
    let start = other.peek().map(|range| range.start);
    let is_first = |range: &&Range<u64>| start.is_none_or(|start| range.start <= start);
    one.next_if(is_first).or_else(|| other.next())
}

/// `ranges` without the clocks in `others`. Both are sorted.
pub(super) fn without(ranges: &[Range<u64>], others: &[Range<u64>]) -> Vec<Range<u64>> {
    let mut left = Vec::new();
    let mut others = others.iter().peekable();
    for range in ranges {
        let mut start = range.start;
        while let Some(other) = others.next_if(|other| other.end <= range.end) {
            left.push(start..other.start);
            start = other.end.max(start);
        }
        let end = others
            .peek()
            .map_or(range.end, |other| other.start.min(range.end));
        left.push(start..end);
    }
    left.retain(|range| !range.is_empty());
    left
}

#[cfg(test)]
#[path = "ranges_tests.rs"]
mod tests;
