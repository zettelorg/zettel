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
//! - Each added letter counts once. If the browser names it as well, it is lost itself, so it is no
//!   proof of anything until its own range has arrived.

use std::collections::{BTreeMap, HashMap};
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

impl Piece {
    fn last(&self) -> u64 {
        let last = self.clocks.iter().map(|range| range.end - 1).max();
        last.unwrap_or(0)
    }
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

/// What an added letter is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Use {
    Free,
    /// It has been counted.
    Counted,
    /// Its own range has not arrived.
    Lost,
}

/// The letters that an update adds.
struct Added {
    letters: Vec<char>,
    uses: Vec<Use>,
    /// The clock of the first letter of each part, and where that is in `letters`.
    parts: Vec<(u64, usize)>,
    /// The parts by what is in them, to find those that are one of the texts without a search.
    by_letters: HashMap<Look, Vec<usize>>,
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
    /// `named` is sorted.
    fn new(added: &[AddedText], named: &[Range<u64>], unknown: usize) -> Self {
        let (mut letters, mut uses, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        for part in added {
            parts.push((part.clock, letters.len()));
            let mut clock = part.clock;
            for letter in part.text.chars() {
                letters.push(letter);
                let is_named = has(named, clock);
                uses.push(if is_named { Use::Lost } else { Use::Free });
                clock += letter.len_utf16() as u64;
            }
        }
        let mut added = Self {
            letters,
            uses,
            parts,
            by_letters: HashMap::new(),
            unknown,
            steps: MOST_STEPS,
        };
        for index in 0..added.parts.len() {
            let look = look_of(added.part(index));
            added.by_letters.entry(look).or_default().push(index);
        }
        added
    }

    /// Where the letters of a part are.
    fn places_of(&self, part: usize) -> Range<usize> {
        let start = |part: usize| {
            self.parts
                .get(part)
                .map_or(self.letters.len(), |(_, at)| *at)
        };
        start(part)..start(part + 1)
    }

    fn part(&self, index: usize) -> &[char] {
        self.letters.get(self.places_of(index)).unwrap_or_default()
    }

    /// Whether these letters were inserted as one piece, which is what a page nearly always does. The last
    /// such piece is used up then.
    fn take_whole(&mut self, piece: &Piece) -> bool {
        let look = look_of(&piece.letters);
        let parts = self
            .by_letters
            .get(&look)
            .map(Vec::as_slice)
            .unwrap_or_default();
        let mut steps = self.steps;
        let found = parts.iter().rposition(|part| {
            let clock = self.parts.get(*part).map_or(0, |(clock, _)| *clock);
            let uses = self.uses.get(self.places_of(*part)).unwrap_or_default();
            let is_free = clock > piece.last() && uses.iter().all(|is_for| *is_for == Use::Free);
            steps = steps.saturating_sub(if is_free { piece.letters.len() } else { 1 });
            steps > 0 && is_free && self.part(*part) == piece.letters
        });
        self.steps = steps;
        let Some(part) = found.and_then(|at| Some(self.by_letters.get_mut(&look)?.remove(at)))
        else {
            return false;
        };
        self.use_up(piece, self.places_of(part));
        true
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
            next += letter.len_utf16() as u64;
            is_before
        });
        let before = before.count();
        // Looking for it costs as much as comparing.
        let at = at + before;
        self.steps = self.steps.saturating_sub(before);
        if self.steps == 0 {
            self.letters.len()
        } else {
            at
        }
    }

    /// Where these letters are, next to each other but for `between` units at most: with as few in
    /// between as possible, and then rather as pieces that were inserted as such than as parts of
    /// others, and then as late as possible. A page puts back what it lost last at the end.
    fn find(&mut self, wanted: &[char], from: usize, between: usize) -> Option<Found> {
        let first = wanted.first()?;
        let mut best: Option<(Found, bool)> = None;
        for start in (from..self.letters.len()).rev() {
            self.steps = self.steps.checked_sub(1)?;
            let is_free = self.uses.get(start) == Some(&Use::Free);
            if !is_free || self.letters.get(start) != Some(first) {
                continue;
            }
            let most = best.as_ref().map_or(between, |(best, _)| best.passed);
            let found = self.follow(wanted, start, most)?;
            if found.places.len() < wanted.len() || found.passed > most {
                continue;
            }
            let is_whole = self.is_whole(&found);
            if found.passed == 0 && is_whole {
                return Some(found);
            }
            let is_better = |(best, was_whole): &(Found, bool)| {
                (found.passed, !is_whole) < (best.passed, !was_whole)
            };
            if best.as_ref().is_none_or(is_better) {
                best = Some((found, is_whole));
            }
        }
        best.map(|(found, _)| found)
    }

    /// Whether they begin where a piece begins and end where one ends.
    fn is_whole(&self, found: &Found) -> bool {
        let begins = |at: usize| {
            let part = self.parts.binary_search_by_key(&at, |(_, start)| *start);
            part.is_ok() || at == self.letters.len()
        };
        let ends = found.places.last().is_some_and(|last| begins(last + 1));
        ends && found.places.first().is_some_and(|first| begins(*first))
    }

    /// As many of them as there are from here on. `None` when that has taken too long.
    fn follow(&mut self, wanted: &[char], start: usize, between: usize) -> Option<Found> {
        let mut found = Found {
            places: Vec::new(),
            passed: 0,
        };
        let mut wanted = wanted.iter().peekable();
        let letters = self.letters.iter().zip(&self.uses).enumerate();
        for (at, (letter, is_for)) in letters.skip(start) {
            self.steps = self.steps.checked_sub(1)?;
            match is_for {
                Use::Counted => continue,
                Use::Free if wanted.next_if_eq(&letter).is_some() => found.places.push(at),
                Use::Free | Use::Lost => found.passed += letter.len_utf16(),
            }
            if wanted.peek().is_none() || found.passed > between {
                break;
            }
        }
        Some(found)
    }

    /// Whether these letters are there. They are used up then.
    fn take(&mut self, piece: &Piece, between: Between) -> bool {
        let from = self.after(piece.last());
        let between = match between {
            Between::Nothing => 0,
            Between::Unknown => self.unknown,
        };
        let Some(found) = self.find(&piece.letters, from, between) else {
            return false;
        };
        self.unknown -= found.passed;
        self.use_up(piece, found.places.into_iter());
        true
    }

    fn use_up(&mut self, piece: &Piece, places: impl Iterator<Item = usize>) {
        for at in places {
            if let Some(is_for) = self.uses.get_mut(at) {
                *is_for = Use::Counted;
            }
        }
        // If the update has brought these letters themselves, they were not lost for good. Now they can
        // stand for what they were a copy of.
        for clocks in &piece.clocks {
            let first = clocks
                .start
                .checked_sub(1)
                .map_or(0, |last| self.after(last));
            let end = self.after(clocks.end - 1);
            let own = self.uses.get_mut(first..end).unwrap_or_default();
            own.iter_mut()
                .filter(|is_for| **is_for == Use::Lost)
                .for_each(|is_for| *is_for = Use::Free);
        }
    }
}

/// How long a text is and how it begins: enough to tell nearly all apart.
type Look = (usize, [Option<char>; 8]);

fn look_of(letters: &[char]) -> Look {
    let mut first = letters.iter().copied();
    (letters.len(), std::array::from_fn(|_| first.next()))
}

fn has(named: &[Range<u64>], clock: u64) -> bool {
    let after = named.partition_point(|range| range.start <= clock);
    let range = after.checked_sub(1).and_then(|at| named.get(at));
    range.is_some_and(|range| range.contains(&clock))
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

/// The clocks in these texts, all by the client that claims, whose letters are on the page again,
/// sorted. See the rule at the top.
pub(crate) fn arrived(
    rescue: &Rescue,
    added: &[AddedText],
    texts: &[UnseenText],
) -> Vec<Range<u64>> {
    let named = rescue.sorted();
    let mut open: Vec<_> = texts.iter().flat_map(|text| pieces(text, &named)).collect();
    // Long texts first: or a single letter could be found in the middle of a word that is wanted too.
    // And of those the newest, because it has the fewest later letters to be found in.
    open.sort_by_key(|piece| std::cmp::Reverse((piece.letters.len(), piece.last())));
    let clocks = open.iter().flat_map(|piece| &piece.clocks);
    let known: u64 = clocks.map(|range| range.end - range.start).sum();
    let unknown = count(&named).saturating_sub(known);
    let unknown = usize::try_from(unknown).unwrap_or(usize::MAX);
    let mut added = Added::new(added, &named, unknown);
    let mut clocks = Vec::new();
    open.retain_mut(|piece| {
        let is_there = added.take_whole(piece);
        if is_there {
            clocks.append(&mut piece.clocks);
        }
        !is_there
    });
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
    clocks.sort_unstable_by_key(|range: &Range<u64>| range.start);
    clocks
}

#[cfg(test)]
#[path = "rescued_tests.rs"]
mod tests;
