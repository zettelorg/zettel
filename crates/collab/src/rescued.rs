//! Which of the characters that a browser says it puts back have arrived.
//!
//! The text has new clocks where it is now, and nothing links them to the old ones. So the browser
//! names the old clocks, and the letters that these had are looked for among those that the update
//! adds. **The rule:**
//!
//! - Each named range is decided for itself, in each note: either all of its letters have arrived or
//!   none has.
//! - They have to be there next to each other, in the order in which they read, under later clocks than
//!   the ones they had. In between there may only be something that the browser has named as well: the
//!   letters that arrived for another range, and as many others as it has named without there being a
//!   note of them (any more). What the author typed in the middle of a text that had died was lost too,
//!   so it is named, and somebody may have deleted it on purpose since. Anything else in between would
//!   let "banana" answer for an "a" that never came.
//! - Letters that the update deletes again count, and so do those for a block that has gone: the first
//!   were its author's decision, and of the others there is a note of their own.
//! - Each added letter counts once.

use std::collections::BTreeMap;
use std::ops::Range;

use zettel_doc::engine::{AddedText, UnseenText};

use crate::frames::Rescue;

/// How many letters are compared before the rest of a claim counts as not arrived. An honest one needs
/// a few thousand. A crafted one could keep the server busy for seconds.
const MOST_STEPS: usize = 1 << 24;

/// The letters of one named range in one text, as they read.
#[derive(Debug, Default)]
struct Piece {
    letters: Vec<char>,
    clocks: Vec<Range<u64>>,
}

/// What a named range has of a text. A letter of two UTF-16 units belongs to a range that has both.
fn pieces(text: &UnseenText, named: &[Range<u64>]) -> Vec<Piece> {
    let mut found: BTreeMap<usize, Piece> = BTreeMap::new();
    let mut clocks = text.clocks.iter().cloned().flatten();
    for letter in text.text.chars() {
        let Some(first) = clocks.next() else {
            break;
        };
        let last = if letter.len_utf16() == 1 {
            first
        } else {
            clocks.next().unwrap_or(first)
        };
        let after = named.partition_point(|range| range.start <= first);
        let range = after.checked_sub(1).and_then(|at| named.get(at));
        if range.is_some_and(|range| range.contains(&first) && range.contains(&last)) {
            let piece = found.entry(after).or_default();
            piece.letters.push(letter);
            match piece.clocks.last_mut() {
                Some(range) if range.end == first => range.end = last + 1,
                Some(_) | None => piece.clocks.push(first..last + 1),
            }
        }
    }
    found.into_values().collect()
}

/// The letters that an update adds.
struct Added {
    /// `None` when it has been counted.
    letters: Vec<Option<char>>,
    /// The clock of the first letter of each part, and where that is in `letters`.
    parts: Vec<(u64, usize)>,
    /// How many UTF-16 units may be passed over, because they were named and nobody knows them.
    unknown: usize,
    steps: usize,
}

/// What may be between the letters of a text, apart from those that have been counted.
#[derive(Debug, Clone, Copy)]
enum Between {
    Nothing,
    /// As many units as were named and nobody knows.
    Unknown,
}

/// Where the letters of a text are, and how many units were passed over.
struct Found {
    places: Vec<usize>,
    passed: usize,
}

impl Added {
    fn new(added: &[AddedText], unknown: usize) -> Self {
        let mut letters = Vec::new();
        let mut parts = Vec::new();
        for part in added {
            parts.push((part.clock, letters.len()));
            letters.extend(part.text.chars().map(Some));
        }
        Self {
            letters,
            parts,
            unknown,
            steps: MOST_STEPS,
        }
    }

    /// Where the letters begin that have a later clock than this.
    fn after(&mut self, clock: u64) -> usize {
        let part = self.parts.partition_point(|(start, _)| *start <= clock);
        let Some((start, at)) = part.checked_sub(1).and_then(|at| self.parts.get(at)) else {
            return 0;
        };
        let end = self
            .parts
            .get(part)
            .map_or(self.letters.len(), |(_, at)| *at);
        let mut next = *start;
        let letters = self.letters.get(*at..end).unwrap_or_default();
        let before = letters.iter().take_while(|letter| {
            let is_before = next <= clock;
            next += letter.map_or(1, |letter| letter.len_utf16() as u64);
            is_before
        });
        let before = before.count();
        // Looking for it costs as much as comparing.
        let Some(steps) = self.steps.checked_sub(before) else {
            return self.letters.len();
        };
        self.steps = steps;
        at + before
    }

    /// Where these letters are, next to each other but for `between` units at most, and for as few as
    /// possible.
    fn find(&mut self, wanted: &[char], from: usize, between: usize) -> Option<Found> {
        let first = wanted.first()?;
        let mut best: Option<Found> = None;
        for start in from..self.letters.len() {
            self.steps = self.steps.checked_sub(1)?;
            if self.letters.get(start) != Some(&Some(*first)) {
                continue;
            }
            let most = best.as_ref().map_or(between, |best| best.passed - 1);
            let found = self.follow(wanted, start, most)?;
            if found.places.len() == wanted.len() && found.passed <= most {
                if found.passed == 0 {
                    return Some(found);
                }
                best = Some(found);
            }
        }
        best
    }

    /// As many of them as there are from here on. `None` when that has taken too long.
    fn follow(&mut self, wanted: &[char], start: usize, between: usize) -> Option<Found> {
        let mut found = Found {
            places: Vec::new(),
            passed: 0,
        };
        let mut wanted = wanted.iter().peekable();
        for (at, letter) in self.letters.iter().enumerate().skip(start) {
            self.steps = self.steps.checked_sub(1)?;
            let Some(letter) = letter else {
                continue;
            };
            if wanted.next_if_eq(&letter).is_some() {
                found.places.push(at);
            } else {
                found.passed += letter.len_utf16();
            }
            if wanted.peek().is_none() || found.passed > between {
                break;
            }
        }
        Some(found)
    }

    /// Whether these letters are there. They are used up then.
    fn take(&mut self, piece: &Piece, between: Between) -> bool {
        let last = piece.clocks.iter().map(|range| range.end - 1).max();
        let from = self.after(last.unwrap_or(0));
        let between = match between {
            Between::Nothing => 0,
            Between::Unknown => self.unknown,
        };
        let Some(found) = self.find(&piece.letters, from, between) else {
            return false;
        };
        self.unknown -= found.passed;
        for at in found.places {
            if let Some(letter) = self.letters.get_mut(at) {
                *letter = None;
            }
        }
        true
    }
}

/// How many clocks are named, each counted once. `named` is sorted.
fn count(named: &[Range<u64>]) -> u64 {
    let (mut units, mut end) = (0, 0);
    for range in named {
        units += range.end.saturating_sub(range.start.max(end));
        end = end.max(range.end);
    }
    units
}

/// The clocks in these texts, all by the client that claims, whose letters are on the page again. See
/// the rule at the top.
pub(crate) fn arrived<'a>(
    rescue: &Rescue,
    added: &[AddedText],
    texts: impl Iterator<Item = &'a UnseenText>,
) -> Vec<Range<u64>> {
    let mut named = rescue.clocks().to_vec();
    named.sort_unstable_by_key(|range| range.start);
    let mut open: Vec<_> = texts.flat_map(|text| pieces(text, &named)).collect();
    // Long texts first: or a single letter could be found in the middle of a word that is wanted too.
    open.sort_by_key(|piece| std::cmp::Reverse(piece.letters.len()));
    let clocks = open.iter().flat_map(|piece| &piece.clocks);
    let known: u64 = clocks.map(|range| range.end - range.start).sum();
    let unknown = count(&named).saturating_sub(known);
    let mut added = Added::new(added, usize::try_from(unknown).unwrap_or(usize::MAX));
    let mut clocks = Vec::new();
    // What stands together first: or a letter that is passed over could be one of another text.
    for between in [Between::Nothing, Between::Unknown] {
        loop {
            let before = open.len();
            open.retain_mut(|piece| {
                let is_there = added.take(piece, between);
                if is_there {
                    clocks.append(&mut piece.clocks);
                }
                !is_there
            });
            // Each one that is found can bring the parts of another together.
            if open.is_empty() || open.len() == before {
                break;
            }
        }
    }
    clocks
}

#[cfg(test)]
#[path = "rescued_tests.rs"]
mod tests;
