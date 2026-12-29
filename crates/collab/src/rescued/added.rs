//! The letters that an update adds, and where a text stands among them.

use std::collections::BTreeSet;
use std::ops::Range;

use zettel_doc::engine::{AddedText, Stands};

use super::has;
use super::named::{Stretch, Text};
use super::numbers::{At, InText, Steps};
use letters::Letters;

/// What an added letter is good for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Use {
    Free,
    /// It is a letter of a text that was found, or of a stretch that stood in one.
    Counted,
    /// Its own clock is named, and the text with that clock has not been found.
    Lost,
}

/// The letters themselves. Nothing in this file gets to one in another way, so that none is compared
/// which was not paid for.
mod letters {
    use std::ops::Range;

    use super::Use;
    use crate::rescued::numbers::{At, Run, Steps};

    pub(super) struct Letters {
        all: Vec<char>,
        uses: Vec<Use>,
        /// How many of them were handed out to be compared. Only tests ask.
        #[cfg(test)]
        pub(super) compared: usize,
    }

    impl Letters {
        pub(super) fn new(all: Vec<char>, uses: Vec<Use>) -> Self {
            Self {
                all,
                uses,
                #[cfg(test)]
                compared: 0,
            }
        }

        /// The place behind the last one.
        pub(super) fn end(&self) -> At {
            At(self.all.len())
        }

        /// The letters at these places, and what each is good for. A step is taken for each of them
        /// first, and one for looking where there is none. `None` when fewer steps are left: then no
        /// letter is read.
        pub(super) fn read(
            &mut self,
            places: &Range<At>,
            steps: &mut Steps,
        ) -> Option<(&[char], &[Use])> {
            steps.pay(places.letters().max(1))?;
            let letters = self.all.get(places.places()).unwrap_or_default();
            let uses = self.uses.get(places.places()).unwrap_or_default();
            #[cfg(test)]
            {
                self.compared += letters.len();
            }
            Some((letters, uses))
        }

        /// Says what these are good for from now on. Whoever says it has compared them before, or as many
        /// others.
        pub(super) fn mark(&mut self, places: &Range<At>, from: Option<Use>, to: Use) {
            let uses = self.uses.get_mut(places.places()).unwrap_or_default();
            let marked = uses
                .iter_mut()
                .filter(|is_for| from.is_none_or(|from| **is_for == from));
            for is_for in marked {
                *is_for = to;
            }
        }
    }
}

/// How far a text is read: the number of the next stretch that has gone from it, the place among the
/// added letters, and the letter of the text that is read next.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Way {
    stretch: usize,
    at: At,
    read: InText,
}

/// A text that is read at a place.
struct Reading<'a> {
    text: &'a Text,
    /// Where the writing ends.
    end: At,
    /// What is still to read.
    ways: Vec<Way>,
    /// Where a stretch was looked for.
    tried: BTreeSet<Way>,
}

/// A string of the update.
struct Part {
    /// The clock of its first letter.
    clock: u64,
    /// Where that letter is.
    at: At,
    /// How many letters of two UTF-16 units the strings before it have.
    wide: usize,
}

/// The letters that an update adds, in the order of their clocks.
pub(super) struct Added {
    letters: Letters,
    parts: Vec<Part>,
    /// The clock of the second UTF-16 unit of each letter that has two, in their order.
    wide: Vec<u64>,
    /// Where each writing begins: strings that stand one behind the other.
    writings: Vec<At>,
    pub(super) steps: Steps,
}

impl Added {
    /// `named` is sorted. `steps` are those that the claim has left.
    pub(super) fn new(added: &[AddedText], named: &[Range<u64>], steps: Steps) -> Self {
        let (mut letters, mut uses, mut parts) = (Vec::new(), Vec::new(), Vec::new());
        let (mut writings, mut wide) = (Vec::new(), Vec::new());
        for part in added {
            let at = At(letters.len());
            match part.stands {
                Stands::Behind if !parts.is_empty() => {}
                Stands::Behind | Stands::Apart => writings.push(at),
            }
            parts.push(Part {
                clock: part.clock,
                at,
                wide: wide.len(),
            });
            let mut clock = part.clock;
            for letter in part.text.chars() {
                letters.push(letter);
                let is_named = has(named, clock);
                uses.push(if is_named { Use::Lost } else { Use::Free });
                clock += letter.len_utf16() as u64;
                if letter.len_utf16() > 1 {
                    wide.push(clock - 1);
                }
            }
        }
        Self {
            letters: Letters::new(letters, uses),
            parts,
            wide,
            writings,
            steps,
        }
    }

    /// The place behind the last letter.
    pub(super) fn end(&self) -> At {
        self.letters.end()
    }

    /// How many letters were compared so far.
    #[cfg(test)]
    pub(super) fn compared(&self) -> usize {
        self.letters.compared
    }

    /// The letter at this place, if the place is in the writing that ends at `end` and the letter is
    /// good for a text. `None` when the steps do not pay for looking at it.
    pub(super) fn free(&mut self, at: At, end: At) -> Option<Option<char>> {
        if at >= end {
            return Some(None);
        }
        let (letters, uses) = self.letters.read(&(at..at + 1), &mut self.steps)?;
        let is_free = uses.first() == Some(&Use::Free);
        Some(letters.first().copied().filter(|_| is_free))
    }

    /// Where the writing with this number begins: behind all letters, if there are not so many.
    pub(super) fn writing(&self, number: usize) -> At {
        let start = self.writings.get(number);
        start.copied().unwrap_or(self.end())
    }

    /// Where the letters begin that have a later clock than this. It is looked up in two sorted lists,
    /// however long the update is: no letter is read for it, and it takes no step.
    pub(super) fn after(&self, clock: u64) -> At {
        let next = self.parts.partition_point(|part| part.clock <= clock);
        let Some(part) = next.checked_sub(1).and_then(|at| self.parts.get(at)) else {
            return At(0);
        };
        let end = self.parts.get(next).map_or(self.end(), |part| part.at);
        // Each letter of two units up to this clock has taken a clock that is no letter's first.
        let second = self.wide.partition_point(|second| *second <= clock);
        let wide = second.saturating_sub(part.wide);
        let units = usize::try_from(clock.saturating_sub(part.clock)).unwrap_or(usize::MAX);
        // So many letters of the string begin before the one that has this clock, which is not later
        // either.
        let not_later = units.saturating_sub(wide).saturating_add(1);
        (part.at + not_later).min(end)
    }

    /// Whether these letters stand here, all of them free and in the writing that ends at `end`. `None`
    /// when that has taken too long.
    fn has_here(&mut self, wanted: &[char], at: At, end: At) -> Option<bool> {
        let places = at..at + wanted.len();
        let (letters, uses) = self.letters.read(&places, &mut self.steps)?;
        let are_free = uses.iter().all(|is_for| *is_for == Use::Free);
        Some(places.end <= end && are_free && letters == wanted)
    }

    /// Where a text can end whose first letters, up to the first stretch that has gone from it, stand in
    /// front of `at`, free and in the writing that ends at `end`: all its letters are there, in that
    /// writing, next to each other but for a stretch that has gone from its note between two of them, all
    /// of it and where it stood. More than one end where such a stretch reads like the letters behind it:
    /// then it can be there or not. `None` when that has taken too long.
    pub(super) fn ends_of_text(&mut self, text: &Text, at: At, end: At) -> Option<Vec<At>> {
        let read = InText(text.head().len());
        if read.0 == text.letters.len() {
            return Some(vec![at]);
        }
        let first = Way {
            stretch: 0,
            at,
            read,
        };
        let mut reading = Reading {
            text,
            end,
            ways: vec![first],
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
    fn read_on(&mut self, reading: &mut Reading<'_>, way: Way) -> Option<Option<At>> {
        let Way {
            mut stretch,
            mut at,
            mut read,
        } = way;
        let Reading { text, end, .. } = *reading;
        while let Some(letter) = text.letters.get(read.0) {
            let gone = text.gone.get(stretch);
            let Some(Stretch { letters, .. }) = gone.filter(|gone| gone.before == read) else {
                if !self.has_here(std::slice::from_ref(letter), at, end)? {
                    return Some(None);
                }
                (at, read) = (at + 1, InText(read.0 + 1));
                continue;
            };
            // Somebody has read on from here.
            if !reading.tried.insert(Way { stretch, at, read }) {
                return Some(None);
            }
            stretch += 1;
            if self.has_here(letters, at, end)? {
                // Without it is another way.
                reading.ways.push(Way { stretch, at, read });
                at = at + letters.len();
            }
        }
        Some(Some(at))
    }

    /// These letters are told what they are, and are no proof of anything else. They were compared when
    /// their place was found.
    pub(super) fn count(&mut self, places: &Range<At>) {
        self.letters.mark(places, None, Use::Counted);
    }

    /// The update has brought the letters with these clocks themselves, and what they were lost with has
    /// been put back. Now they can be the copy of something else. They are no more than the letters of
    /// the text that was found, which were compared for that.
    pub(super) fn free_own(&mut self, clocks: &[Range<u64>]) {
        for clocks in clocks {
            let first = clocks.start.checked_sub(1);
            let first = first.map_or(At(0), |before| self.after(before));
            let end = self.after(clocks.end - 1);
            self.letters.mark(&(first..end), Some(Use::Lost), Use::Free);
        }
    }
}

#[cfg(test)]
#[path = "added_tests.rs"]
mod tests;
