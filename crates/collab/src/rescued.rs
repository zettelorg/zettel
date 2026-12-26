//! Which of the characters that a browser says it puts back have arrived.
//!
//! The text has new clocks where it is now, and nothing links them to the old ones. So the browser
//! names the old clocks, and the letters that these had are looked for among those that the update
//! adds. **The rule:**
//!
//! - Each named range is decided for itself, in each note: either all of its letters have arrived or
//!   none has.
//! - They have to be there next to each other, in the order in which they read, under later clocks than
//!   the ones they had. Only letters that arrived for another named range may be in between: what the
//!   author typed in the middle of a text that had died was lost as well, so it is named too. Anything
//!   else in between would let "banana" answer for an "a" that never came.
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
    steps: usize,
}

impl Added {
    fn new(added: &[AddedText]) -> Self {
        let mut letters = Vec::new();
        let mut parts = Vec::new();
        for part in added {
            parts.push((part.clock, letters.len()));
            letters.extend(part.text.chars().map(Some));
        }
        Self {
            letters,
            parts,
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

    /// Where these letters are, next to each other but for those that have been counted already.
    fn find(&mut self, wanted: &[char], from: usize) -> Option<Vec<usize>> {
        let first = wanted.first()?;
        for start in from..self.letters.len() {
            self.steps = self.steps.checked_sub(1)?;
            if self.letters.get(start) == Some(&Some(*first)) {
                let found = self.follow(wanted, start)?;
                if found.len() == wanted.len() {
                    return Some(found);
                }
            }
        }
        None
    }

    /// As many of them as there are from here on. `None` when that has taken too long.
    fn follow(&mut self, wanted: &[char], start: usize) -> Option<Vec<usize>> {
        let mut found = Vec::new();
        let mut wanted = wanted.iter().peekable();
        for (at, letter) in self.letters.iter().enumerate().skip(start) {
            self.steps = self.steps.checked_sub(1)?;
            let Some(letter) = letter else {
                continue;
            };
            if wanted.next_if_eq(&letter).is_none() {
                break;
            }
            found.push(at);
            if wanted.peek().is_none() {
                break;
            }
        }
        Some(found)
    }

    fn use_up(&mut self, found: &[usize]) {
        for at in found {
            if let Some(letter) = self.letters.get_mut(*at) {
                *letter = None;
            }
        }
    }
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
    let mut added = Added::new(added);
    let mut clocks = Vec::new();
    loop {
        let before = open.len();
        open.retain_mut(|piece| {
            let last = piece.clocks.iter().map(|range| range.end - 1).max();
            let from = added.after(last.unwrap_or(0));
            let found = added.find(&piece.letters, from);
            if let Some(found) = &found {
                added.use_up(found);
                clocks.append(&mut piece.clocks);
            }
            found.is_none()
        });
        // Each one that is found can bring the parts of another together.
        if open.is_empty() || open.len() == before {
            break;
        }
    }
    clocks
}

#[cfg(test)]
#[path = "rescued_tests.rs"]
mod tests;
