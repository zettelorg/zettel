//! Which of the characters that a browser says it puts back have arrived.
//!
//! The text has new clocks where it is now, and nothing links them to the old ones. So the browser
//! names the old clocks, and the letters that these had are looked for among those that the update
//! adds. A claim proves nothing: it says where to look. **The rule:**
//!
//! - **A text** is the letters of one named range that are waited for and stand next to each other in one
//!   note, as they read. A letter of the note that is waited for and is not of this range ends the text:
//!   the rest of the range is another text. Letters that have gone from the note between two letters of a
//!   text do not end it. They are a stretch that has gone, and the text has it with its place. Clocks that
//!   are in no note make no text, and count for nothing.
//! - **A writing** is what the update writes in one go: one string, or strings of which each stands
//!   directly behind the one before, as a page writes a sentence that has a bold word. A clock says when a
//!   letter was written and not where: what somebody types while their page puts a text back comes next
//!   by the clock, at any place, and is a writing of its own.
//! - **A text has arrived** when one writing has all its letters, in their order and next to each other,
//!   under later clocks than the ones they had. Between two of them there is nothing, or the stretch that
//!   has gone from the note at that place, all of it and as it was: somebody may have deleted a word on
//!   purpose since, of which a page that puts back what it saw has not heard.
//! - There is no number of letters that may be in between. A letter stands between the letters of a text
//!   for one reason only, which is tied to that text, that place and those letters. Anything else would
//!   let "banana" answer for an "a" that never came, or a new word for the end of a lost one.
//! - Each added letter counts once: for one text, or for one stretch that stood in one. Letters that the
//!   update deletes again count, and so do those for a block that has gone: the first were its author's
//!   decision, and of the others there is a note of their own. If the browser names an added letter as
//!   well, it is lost itself, so it is no proof of anything until its own text has arrived.
//! - **All texts are decided together.** No more places are taken for texts of the same letters than
//!   there are such texts, and no letter is taken twice. A text is certain where its letters begin at no
//!   more places than there are texts of them: such are taken first, all at once, and then the rest is
//!   looked at again. If a stretch that has gone from such a text reads like the letters behind it, the
//!   text is taken without it, and those letters are left for the rest. A letter alone can be in many
//!   words, and is told from them only when the words are known. Where the letters that are left can be
//!   texts in more than one way, the way is taken in which the most letters are letters of a text. What
//!   that has not found when the steps are used up has not arrived.
//!
//! **What the room does not know explains nothing.** Letters that were named and of which no note has ever
//! known, or of which the note is gone because nothing of it was left, or that had gone from a note when
//! the room was opened again, are like any others. A text with such letters between its own has not
//! arrived, and the room puts it back: then it is on the page twice, and no letter is lost. The same holds
//! for a page that names a sentence as one range although something else stands in it by now, if that came
//! for a block that was gone already and has a note of its own. An editor names what was typed into a
//! sentence as a range of its own, and the two halves of the sentence with it.

use std::collections::HashMap;
use std::ops::Range;

use zettel_doc::engine::{AddedText, Remains};

use crate::frames::Rescue;
use added::Added;
use named::{Stretch, Text, named_texts};
use places::{Place, most_letters};

mod added;
mod named;
mod places;

/// How many letters are compared before the rest of a claim counts as not arrived. An honest one needs
/// a few thousand. A crafted one could keep the server busy for seconds.
const MOST_STEPS: usize = 1 << 24;

/// How many places are weighed against each other at once. Those behind them come in their turn.
const MOST_PLACES: usize = 1 << 16;

fn has(named: &[Range<u64>], clock: u64) -> bool {
    let after = named.partition_point(|range| range.start <= clock);
    let range = after.checked_sub(1).and_then(|at| named.get(at));
    range.is_some_and(|range| range.contains(&clock))
}

/// Texts of the same letters, with the same stretches gone from them. Where one of them can stand, each
/// of them can that is old enough.
struct Shape<'a> {
    /// One of them.
    text: &'a Text,
    /// Those that are waited for, each with the place from which the added letters are newer than it.
    /// Sorted by that place.
    open: Vec<(usize, usize)>,
}

impl Shape<'_> {
    /// How many of them can stand at this place: the first so many.
    fn can_stand_at(&self, start: usize) -> usize {
        self.open.partition_point(|(_, from)| *from <= start)
    }

    /// The newest of them that can stand at this place. It is waited for no more. The places of a
    /// shape are given out last first, so each that was counted on gets one.
    fn take(&mut self, start: usize) -> Option<usize> {
        let newest = self.can_stand_at(start).checked_sub(1)?;
        Some(self.open.remove(newest).0)
    }
}

/// The texts that are looked for.
struct Search<'a> {
    added: Added,
    texts: &'a [Text],
    /// Sorted by the letters that they begin with, so that those which can begin at a place are found
    /// without looking at the others.
    shapes: Vec<Shape<'a>>,
    found: Vec<usize>,
}

impl<'a> Search<'a> {
    fn new(mut added: Added, texts: &'a [Text]) -> Self {
        let mut same: HashMap<(&[char], &[Stretch]), usize> = HashMap::new();
        let mut shapes: Vec<Shape<'a>> = Vec::new();
        for (index, text) in texts.iter().enumerate() {
            let shape = *same.entry((&text.letters, &text.gone)).or_insert_with(|| {
                let open = Vec::new();
                shapes.push(Shape { text, open });
                shapes.len() - 1
            });
            let from = added.after(text.last());
            if let Some(shape) = shapes.get_mut(shape) {
                shape.open.push((index, from));
            }
        }
        shapes.sort_by(|one, other| one.text.head().cmp(other.text.head()));
        for shape in &mut shapes {
            shape.open.sort_by_key(|(_, from)| *from);
        }
        Self {
            added,
            texts,
            shapes,
            found: Vec::new(),
        }
    }

    /// The shapes whose first letters stand at this place, with where each ends there. A text is in one
    /// writing: no letter behind the `end` of this one is read for it. `None` when that has taken too
    /// long.
    fn that_stand_at(&mut self, start: usize, end: usize, places: &mut Vec<Place>) -> Option<()> {
        // Those that begin with the letters that were read so far.
        let mut among = 0..self.shapes.len();
        for read in 0.. {
            // The first of them have no more letters before their first stretch: these were read.
            while let Some(shape) = self.shapes.get(among.start) {
                if among.is_empty() || shape.text.head().len() > read {
                    break;
                }
                if shape.can_stand_at(start) > 0 {
                    let ends = self.added.ends_of_text(shape.text, start + read, end)?;
                    places.extend(ends.into_iter().map(|end| Place {
                        letters: start..end,
                        shape: among.start,
                        of_text: shape.text.letters.len(),
                    }));
                }
                among.start += 1;
            }
            let is_wanted = start + read < end && !among.is_empty();
            let Some(letter) = self.added.free(start + read).filter(|_| is_wanted) else {
                break;
            };
            self.added.steps = self.added.steps.checked_sub(1)?;
            let shapes = self.shapes.get(among.clone()).unwrap_or_default();
            let next = |shape: &Shape<'_>| shape.text.head().get(read).copied();
            let before = shapes.partition_point(|shape| next(shape) < Some(letter));
            let with = shapes.partition_point(|shape| next(shape) <= Some(letter));
            among = among.start + before..among.start + with;
        }
        Some(())
    }

    /// The places where texts that are waited for can stand now, up to as many as are weighed at once.
    /// Fewer when that has taken too long.
    fn places(&mut self) -> Vec<Place> {
        let mut places = Vec::new();
        // The writing that `start` is in, and where it ends: the next one begins there.
        let (mut writing, mut end) = (0, 0);
        for start in 0..self.added.len() {
            let Some(steps) = self.added.steps.checked_sub(1) else {
                break;
            };
            self.added.steps = steps;
            while start >= end {
                writing += 1;
                end = self.added.writing(writing);
            }
            let is_read = self.that_stand_at(start, end, &mut places);
            if is_read.is_none() || places.len() >= MOST_PLACES {
                break;
            }
        }
        places
    }

    /// Those of the places at which a text stands for certain: its letters begin at no more places than
    /// there are texts of them. A text can end in more than one way where it begins, if a stretch that has
    /// gone from it reads like the letters behind it. That is one place, and the text is taken without the
    /// stretch: the letters are left for what is looked at next. A letter alone can be found in many
    /// words, and then it is not known which one it is before the words are told what they are.
    fn certain(&self, places: &[Place]) -> Vec<Place> {
        let begins = |place: &Place| (place.shape, place.letters.start);
        // The ends of a text that begins at a letter come one after the other, the nearest first.
        let ends = places.chunk_by(|one, other| begins(one) == begins(other));
        let nearest: Vec<&Place> = ends.filter_map(<[Place]>::first).collect();
        let mut many = vec![0_usize; self.shapes.len()];
        for place in &nearest {
            if let Some(many) = many.get_mut(place.shape) {
                *many += 1;
            }
        }
        let is_certain = |place: &&Place| {
            let texts = self.shapes.get(place.shape).map(|shape| shape.open.len());
            many.get(place.shape) <= texts.as_ref()
        };
        nearest.into_iter().filter(is_certain).cloned().collect()
    }

    /// Looks once at all that was added. Returns whether there is reason to do so again: a text was found
    /// and more are waited for.
    fn look(&mut self) -> bool {
        let mut places = self.places();
        if places.len() < MOST_PLACES {
            let certain = self.certain(&places);
            if !certain.is_empty() {
                places = certain;
            }
        }
        let shapes = &self.shapes;
        let texts = |place: &Place| {
            let shape = shapes.get(place.shape);
            shape.map_or(0, |shape| shape.can_stand_at(place.letters.start))
        };
        let before = self.found.len();
        let taken = most_letters(places, texts, &mut self.added.steps);
        for place in taken.into_iter().rev() {
            let text = self.shapes.get_mut(place.shape);
            let Some(text) = text.and_then(|shape| shape.take(place.letters.start)) else {
                continue;
            };
            self.added.count(place.letters);
            self.found.push(text);
            let clocks = self.texts.get(text).map(|text| text.clocks.as_slice());
            self.added.free_own(clocks.unwrap_or_default());
        }
        let is_open = self.shapes.iter().any(|shape| !shape.open.is_empty());
        is_open && self.found.len() > before && self.added.steps > 0
    }
}

/// The clocks in these notes, all by the client that claims, whose letters are on the page again,
/// sorted, and how many letters were compared for that. See the rule at the top.
pub(crate) fn arrived(
    rescue: &Rescue,
    added: &[AddedText],
    notes: &[&Remains],
) -> (Vec<Range<u64>>, usize) {
    let named = rescue.sorted();
    let texts = named_texts(notes, &named);
    let mut search = Search::new(Added::new(added, &named), &texts);
    while search.look() {}
    let found = search.found.iter().filter_map(|text| texts.get(*text));
    let mut clocks: Vec<_> = found.flat_map(|text| text.clocks.clone()).collect();
    clocks.sort_unstable_by_key(|range: &Range<u64>| range.start);
    (clocks, MOST_STEPS - search.added.steps)
}

#[cfg(test)]
#[path = "rescued_tests.rs"]
mod tests;

#[cfg(test)]
#[path = "rescued/judge.rs"]
mod judge;

#[cfg(test)]
#[path = "rescued/gone_tests.rs"]
mod gone_tests;

#[cfg(test)]
#[path = "rescued/many_tests.rs"]
mod many_tests;

#[cfg(test)]
#[path = "rescued/sentence_tests.rs"]
mod sentence_tests;

#[cfg(test)]
#[path = "rescued/together_tests.rs"]
mod together_tests;

#[cfg(test)]
#[path = "rescued/typed_tests.rs"]
mod typed_tests;
