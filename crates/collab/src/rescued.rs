//! Which of the characters that a browser says it puts back have arrived.
//!
//! The text has new clocks where it is now, and nothing links them to the old ones. So the browser
//! names the old clocks, and the letters that these had are looked for among those that the update
//! adds. **The rule:**
//!
//! - Each named range is decided for itself, in each note: either all of its letters have arrived or
//!   none has.
//! - They have to be there next to each other, in the order in which they read, under later clocks than
//!   the ones they had. In between there may only be something that the browser has named as well: all the
//!   letters of another range, one after the other, and as many others as it has named without there being a
//!   note of them (any more). What the author typed in the middle of a text that had died was lost too,
//!   so it is named, and somebody may have deleted it on purpose since. Anything else in between would
//!   let "banana" answer for an "a" that never came.
//! - Letters that the update deletes again count, and so do those for a block that has gone: the first
//!   were its author's decision, and of the others there is a note of their own.
//! - Each added letter counts once. If the browser names it as well, it is lost itself, so it is no
//!   proof of anything until its own range has arrived.
//!
//! **What a page puts back, and what is taken for it.** A page puts back what it saw: its texts as they stood,
//! one typed into the other, and with them what somebody has deleted on purpose since they died, of which there
//! is no note any more. So a piece that the update inserts is first read as a whole (`weave`): each of its
//! letters is the next one of the text that it is in, or the first one of another text, which ends before the
//! one around it goes on, or it is of no text. A piece has no more letters of no text than were named without a
//! note. Those of them that are between the letters of a text are the "others" of the rule, and all pieces
//! together have no more of these than were named without a note.
//!
//! A piece is read with as few letters of no text as it takes. A letter that is passed over although it is one
//! of a text leaves the rest of that text to stand for another one: "cat" without its "c" is "at", and if "at"
//! was named and never sent, it would count as there, and nobody would put it back. Read with the fewest, the
//! letters that are there are all the texts that they can be, and the room puts back what is not among them. A
//! page that has sent all that it names loses nothing either way. But what one piece passes over without need
//! is missing for the next one, whose text is on the page twice then. So the piece of which the most letters are
//! read as texts is read first, and of two such the one that needs fewer between the letters of a text: a new
//! word that looks like a lost one with a letter more, "w13;" beside "w1;", would take from a sentence what
//! that needs for the word that was deleted in it.
//!
//! What cannot be read like this is looked for one text at a time: where it stands together, and then with
//! letters in between.

use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::ops::Range;

use zettel_doc::engine::{AddedText, UnseenText};

use crate::frames::Rescue;
use weave::{Reading, Texts};

mod weave;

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
        Self {
            letters,
            uses,
            parts,
            unknown,
            steps: MOST_STEPS,
        }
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

    /// The clock of the letter at this place, or of the first one of its part: all of a part are as new.
    fn clock_of(&self, at: usize) -> u64 {
        let part = self.parts.partition_point(|(_, start)| *start <= at);
        let part = part.checked_sub(1).and_then(|part| self.parts.get(part));
        part.map_or(0, |(clock, start)| clock + (at - start) as u64)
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
            let is_whole = self.is_whole(&found.places);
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
    fn is_whole(&self, places: &[usize]) -> bool {
        let begins = |at: usize| {
            let part = self.parts.binary_search_by_key(&at, |(_, start)| *start);
            part.is_ok() || at == self.letters.len()
        };
        let ends = places.last().is_some_and(|last| begins(last + 1));
        ends && places.first().is_some_and(|first| begins(*first))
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

/// The texts that are looked for.
struct Search<'a> {
    added: Added,
    texts: Texts<'a>,
    pieces: &'a [Piece],
}

impl<'a> Search<'a> {
    /// Looks once for each that is open. Returns whether there is reason to do so again: each one that is
    /// found can bring the parts of another together.
    fn go_through(&mut self, look: impl Fn(&mut Self, usize, &'a Piece)) -> bool {
        let before = self.texts.count_open();
        for (index, piece) in self.pieces.iter().enumerate() {
            if self.texts.is_open(index) {
                look(self, index, piece);
            }
        }
        let after = self.texts.count_open();
        after > 0 && after < before
    }

    /// Reads the parts that are nothing but named texts, and then those that have letters of no text in them
    /// as well: the ones of which the most is read as texts that are looked for first, and of those the ones
    /// that need the fewest between the letters of a text. It reads each of these again then, because the parts
    /// before it have taken texts and letters.
    fn read_parts(&mut self) {
        let parts = (0..self.added.parts.len()).rev();
        for part in parts.clone() {
            self.read_part(part, 0);
        }
        if self.added.unknown == 0 {
            return;
        }
        // Half of the steps stay for what this does not find, and is looked for apart then.
        let kept = self.added.steps / 2;
        self.added.steps -= kept;
        let fewest = |part| {
            let reading = self.added.read_with_fewest(part, &self.texts)?;
            let read = reading.owners.iter();
            let read = read.filter(|(_, text)| self.texts.is_open(*text)).count();
            Some((Reverse(read), reading.inside, reading.passed, part))
        };
        let mut parts: Vec<_> = parts.filter_map(fewest).collect();
        parts.sort_by_key(|(read, inside, passed, _)| (*read, *inside, *passed));
        for (_, inside, passed, part) in parts {
            if inside <= self.added.unknown {
                self.read_part(part, passed);
            }
        }
        self.added.steps += kept;
    }

    fn read_part(&mut self, part: usize, most_passed: usize) {
        if let Some(reading) = self.added.read_part(part, &self.texts, most_passed) {
            self.settle(reading);
        }
    }

    /// With nothing in between but other texts.
    fn take_together(&mut self, index: usize, piece: &Piece) {
        if self.added.take(piece, Between::Nothing) {
            return self.texts.close(index);
        }
        if let Some(reading) = self.added.find_woven(index, &self.texts) {
            self.settle(reading);
        }
    }

    fn settle(&mut self, reading: Reading) {
        let Reading {
            mut owners, inside, ..
        } = reading;
        let mut is_found = false;
        owners.sort_by_key(|(_, text)| *text);
        for letters in owners.chunk_by(|(_, one), (_, other)| one == other) {
            let text = letters.first().map(|(_, text)| *text);
            // A text may have been found somewhere else, and this only says why its letters are here.
            let text = text.filter(|text| self.texts.is_open(*text));
            let Some((text, piece)) = text.and_then(|text| Some((text, self.pieces.get(text)?)))
            else {
                continue;
            };
            self.added.use_up(piece, letters.iter().map(|(at, _)| *at));
            self.texts.close(text);
            is_found = true;
        }
        // Letters were passed over only for a text that was looked for.
        if is_found {
            self.added.unknown = self.added.unknown.saturating_sub(inside);
        }
    }

    fn take_apart(&mut self, index: usize, piece: &Piece) {
        if self.added.take(piece, Between::Unknown) {
            self.texts.close(index);
        }
    }
}

/// The clocks in these texts, all by the client that claims, whose letters are on the page again,
/// sorted, and how many letters were compared for that. See the rule at the top.
pub(crate) fn arrived(
    rescue: &Rescue,
    added: &[AddedText],
    texts: &[UnseenText],
) -> (Vec<Range<u64>>, usize) {
    let named = rescue.sorted();
    let mut pieces: Vec<_> = texts.iter().flat_map(|text| pieces(text, &named)).collect();
    // Long texts first: or a single letter could be found in the middle of a word that is wanted too.
    // And of those the newest, because it has the fewest later letters to be found in.
    pieces.sort_by_key(|piece| Reverse((piece.letters.len(), piece.last())));
    let known = pieces.iter().flat_map(|piece| &piece.clocks);
    let known: u64 = known.map(|range| range.end - range.start).sum();
    let unknown = count(&named).saturating_sub(known);
    let unknown = usize::try_from(unknown).unwrap_or(usize::MAX);
    let mut search = Search {
        added: Added::new(added, &named, unknown),
        texts: Texts::new(&pieces),
        pieces: &pieces,
    };
    search.read_parts();
    // What stands together first: or a letter that is passed over could be one of another text.
    search.go_through(Search::take_together);
    while search.go_through(Search::take_apart) {}
    let found = pieces.iter().enumerate();
    let found = found.filter(|(text, _)| !search.texts.is_open(*text));
    let mut clocks: Vec<_> = found.flat_map(|(_, piece)| piece.clocks.clone()).collect();
    clocks.sort_unstable_by_key(|range: &Range<u64>| range.start);
    (clocks, MOST_STEPS - search.added.steps)
}

#[cfg(test)]
#[path = "rescued_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rescued/passed_tests.rs"]
mod passed_tests;

#[cfg(test)]
#[path = "rescued/typed_tests.rs"]
mod typed_tests;
