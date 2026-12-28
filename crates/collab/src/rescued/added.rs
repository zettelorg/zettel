//! The letters that an update adds, and where a text stands among them.

use std::collections::BTreeSet;
use std::ops::Range;

use zettel_doc::engine::{AddedText, Stands};

use super::named::{Stretch, Text};
use super::{MOST_STEPS, has};

/// What an added letter is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    Free,
    /// It is a letter of a text that was found, or of a stretch that stood in one.
    Counted,
    /// Its own clock is named, and the text with that clock has not been found.
    Lost,
}

/// How far a text is read: the next stretch that has gone from it, the place and the letter of the text.
type Way = (usize, usize, usize);

/// A text that is read at a place.
struct Reading<'a> {
    text: &'a Text,
    /// Where the writing ends.
    end: usize,
    /// What is still to read.
    ways: Vec<Way>,
    /// Where a stretch was looked for.
    tried: BTreeSet<Way>,
}

/// The letters that an update adds, in the order of their clocks.
pub(super) struct Added {
    letters: Vec<char>,
    uses: Vec<Use>,
    /// The clock of the first letter of each string, and where that is in `letters`.
    parts: Vec<(u64, usize)>,
    /// Where each writing begins: strings that stand one behind the other.
    writings: Vec<usize>,
    pub(super) steps: usize,
}

impl Added {
    /// `named` is sorted.
    pub(super) fn new(added: &[AddedText], named: &[Range<u64>]) -> Self {
        let (mut letters, mut uses, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        let mut writings = Vec::new();
        for part in added {
            match part.stands {
                Stands::Behind if !parts.is_empty() => {}
                Stands::Behind | Stands::Apart => writings.push(letters.len()),
            }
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
            writings,
            steps: MOST_STEPS,
        }
    }

    pub(super) fn len(&self) -> usize {
        self.letters.len()
    }

    /// The letter at this place, if it is good for a text.
    pub(super) fn free(&self, at: usize) -> Option<char> {
        let is_free = self.uses.get(at) == Some(&Use::Free);
        self.letters.get(at).copied().filter(|_| is_free)
    }

    /// Where the writing with this number begins: behind all letters, if there are not so many.
    pub(super) fn writing(&self, number: usize) -> usize {
        let start = self.writings.get(number);
        start.copied().unwrap_or(self.letters.len())
    }

    /// Where the letters begin that have a later clock than this.
    pub(super) fn after(&mut self, clock: u64) -> usize {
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

    /// Whether these letters stand here, all of them free and in the writing that ends at `end`. `None`
    /// when that has taken too long.
    fn has_here(&mut self, wanted: &[char], at: usize, end: usize) -> Option<bool> {
        self.steps = self.steps.checked_sub(wanted.len().max(1))?;
        let places = at..at + wanted.len();
        let is_inside = places.end <= end;
        let letters = self.letters.get(places.clone());
        let uses = self.uses.get(places).unwrap_or_default();
        let are_free = uses.iter().all(|is_for| *is_for == Use::Free);
        Some(is_inside && are_free && letters == Some(wanted))
    }

    /// Where a text can end whose first letters, up to the first stretch that has gone from it, stand in
    /// front of `at`, free and in the writing that ends at `end`: all its letters are there, in that
    /// writing, next to each other but for a stretch that has gone from its note between two of them, all
    /// of it and where it stood. More than one end where such a stretch reads like the letters behind it:
    /// then it can be there or not. `None` when that has taken too long.
    pub(super) fn ends_of_text(
        &mut self,
        text: &Text,
        at: usize,
        end: usize,
    ) -> Option<Vec<usize>> {
        let read = text.head().len();
        if read == text.letters.len() {
            return Some(vec![at]);
        }
        let mut reading = Reading {
            text,
            end,
            ways: vec![(0, at, read)],
            tried: BTreeSet::new(),
        };
        let mut ends = BTreeSet::new();
        while let Some(way) = reading.ways.pop() {
            ends.extend(self.read_on(&mut reading, way)?);
        }
        Some(ends.into_iter().collect())
    }

    /// Reads the rest of a text, with each stretch that is there. Where the text ends, if all of it is
    /// there. `None` when that has taken too long.
    fn read_on(&mut self, reading: &mut Reading<'_>, way: Way) -> Option<Option<usize>> {
        let (mut stretch, mut at, mut read) = way;
        let Reading { text, end, .. } = *reading;
        while let Some(letter) = text.letters.get(read) {
            let gone = text.gone.get(stretch);
            let Some(Stretch { letters, .. }) = gone.filter(|gone| gone.before == read) else {
                if !self.has_here(std::slice::from_ref(letter), at, end)? {
                    return Some(None);
                }
                (at, read) = (at + 1, read + 1);
                continue;
            };
            // Somebody has read on from here.
            if !reading.tried.insert((stretch, at, read)) {
                return Some(None);
            }
            stretch += 1;
            if self.has_here(letters, at, end)? {
                // Without it is another way.
                reading.ways.push((stretch, at, read));
                at += letters.len();
            }
        }
        Some(Some(at))
    }

    /// These letters are told what they are, and are no proof of anything else.
    pub(super) fn count(&mut self, places: Range<usize>) {
        let uses = self.uses.get_mut(places).unwrap_or_default();
        uses.fill(Use::Counted);
    }

    /// The update has brought the letters with these clocks themselves, and what they were lost with has
    /// been put back. Now they can be the copy of something else.
    pub(super) fn free_own(&mut self, clocks: &[Range<u64>]) {
        for clocks in clocks {
            let first = clocks
                .start
                .checked_sub(1)
                .map_or(0, |last| self.after(last));
            let end = self.after(clocks.end - 1);
            let own = self.uses.get_mut(first..end).unwrap_or_default();
            for is_for in own.iter_mut().filter(|is_for| **is_for == Use::Lost) {
                *is_for = Use::Free;
            }
        }
    }
}
