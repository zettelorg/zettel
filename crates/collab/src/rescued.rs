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
//! - **Neighbours first.** Texts that stand next to each other in a note are looked for as one text first:
//!   the named letters there, whatever range each is of, with what has gone from between them. A page that
//!   puts a block back writes them so, and where it does, it is known which letters are whose, although
//!   each of their words may be on the page a hundred times. If all that is waited for is found so, all of
//!   it has arrived, as each text of it has: its letters are there, in one writing and under later clocks
//!   than any of them had. If not all of it is found so, none of that counts, and every text is looked for
//!   by itself from the beginning, all of them together. That is known as soon as one of them stands
//!   nowhere, and nothing more is done for it then.
//!
//! **The work is bounded.** The update and the notes are read once, the texts are sorted once, and where
//! a text can begin by its clocks is looked up, which reads no letter. After that every letter that is
//! compared, every shape that is looked at or asked and every way that is weighed takes its steps from
//! [`Steps`] before it is done, and a claim has [`MOST_STEPS`] of them.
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
use named::{Passage, Stretch, Text, passages_of};
use numbers::{At, Run, ShapeNo, Steps, TextNo};
use places::{Place, most_letters};

mod added;
mod named;
mod numbers;
mod places;

/// How many steps a claim has: about so many letters are compared before the rest of it counts as not
/// arrived. A page that puts back what it saw needs about three for each letter that it writes when
/// little of the text repeats. Text that repeats takes more: a million for a pasted log of five thousand
/// lines, and about two hundred thousand for eight short sentences that are written with two letters. It
/// takes more again when the texts are not all there as the neighbours that they were, and have to be
/// told apart one by one: then texts of very few different words, of which many begin alike, can use the
/// steps up, and are on the page twice. A crafted claim could keep the server busy for seconds without
/// them.
const MOST_STEPS: usize = 1 << 24;

/// How many places are weighed against each other at once. Those behind them come in their turn.
const MOST_PLACES: usize = 1 << 16;

fn has(named: &[Range<u64>], clock: u64) -> bool {
    let after = named.partition_point(|range| range.start <= clock);
    let range = after.checked_sub(1).and_then(|at| named.get(at));
    range.is_some_and(|range| range.contains(&clock))
}

/// A text that is waited for.
struct Waiting {
    text: TextNo,
    /// From here on the added letters are newer than it.
    from: At,
}

/// Texts of the same letters, with the same stretches gone from them. Where one of them can stand, each
/// of them can that is old enough.
struct Shape<'a> {
    /// One of them.
    text: &'a Text,
    /// Those that are waited for, sorted by the place from which each can stand.
    open: Vec<Waiting>,
}

impl Shape<'_> {
    /// How many of them can stand at this place: the first so many.
    fn can_stand_at(&self, start: At) -> usize {
        self.open.partition_point(|waiting| waiting.from <= start)
    }

    /// The newest of them that can stand at this place. It is waited for no more. The places of a
    /// shape are given out last first, so each that was counted on gets one. Those behind it move up,
    /// which is a step for each: `None` also when the steps do not pay for that.
    fn take(&mut self, start: At, steps: &mut Steps) -> Option<TextNo> {
        let can_stand = self.can_stand_at(start);
        let newest = can_stand.checked_sub(1)?;
        steps.pay(self.open.len() - can_stand)?;
        Some(self.open.remove(newest).text)
    }
}

/// What counts of the texts that are found.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Wanted {
    /// Each of them.
    Each,
    /// All of them or none: when one stands nowhere, the others are looked for no more.
    All,
}

/// The texts that are looked for.
struct Search<'a> {
    added: Added,
    wanted: Wanted,
    texts: Vec<&'a Text>,
    /// Sorted by the letters that they begin with, so that those which can begin at a place are found
    /// without looking at the others.
    shapes: Vec<Shape<'a>>,
    found: Vec<TextNo>,
}

impl<'a> Search<'a> {
    fn new(added: Added, texts: Vec<&'a Text>, wanted: Wanted) -> Self {
        let mut same: HashMap<(&[char], &[Stretch]), usize> = HashMap::new();
        let mut shapes: Vec<Shape<'a>> = Vec::new();
        for (index, &text) in texts.iter().enumerate() {
            let from = added.after(text.last());
            let shape = *same.entry((&text.letters, &text.gone)).or_insert_with(|| {
                let open = Vec::new();
                shapes.push(Shape { text, open });
                shapes.len() - 1
            });
            let text = TextNo(index);
            if let Some(shape) = shapes.get_mut(shape) {
                shape.open.push(Waiting { text, from });
            }
        }
        shapes.sort_by(|one, other| one.text.head().cmp(other.text.head()));
        for shape in &mut shapes {
            shape.open.sort_by_key(|waiting| waiting.from);
        }
        Self {
            added,
            wanted,
            texts,
            shapes,
            found: Vec::new(),
        }
    }

    /// Looks for these texts until nothing more is found.
    fn done(added: Added, texts: Vec<&'a Text>, wanted: Wanted) -> Self {
        let mut search = Self::new(added, texts, wanted);
        while search.look() {}
        search
    }

    /// The shapes whose first letters stand at this place, with where each ends there. A text is in one
    /// writing: no letter behind the `end` of this one is read for it. `None` when that has taken too
    /// long.
    fn that_stand_at(&mut self, start: At, end: At, places: &mut Vec<Place>) -> Option<()> {
        // Those that begin with the letters that were read so far.
        let mut among = 0..self.shapes.len();
        for read in 0.. {
            // The first of them have no more letters before their first stretch: these were read.
            while let Some(shape) = self.shapes.get(among.start) {
                if among.is_empty() || shape.text.head().len() > read {
                    break;
                }
                // To look at a shape is a step, whether one of its texts can stand here or not.
                self.added.steps.pay(1)?;
                if shape.can_stand_at(start) > 0 {
                    let ends = self.added.ends_of_text(shape.text, start + read, end)?;
                    places.extend(ends.into_iter().map(|end| Place {
                        letters: start..end,
                        shape: ShapeNo(among.start),
                        of_text: shape.text.letters.len(),
                    }));
                }
                among.start += 1;
            }
            // Nothing behind the writing is read, and nothing where no text can stand.
            let is_worth_it = self.is_worth_reading(&among, read, start..end)?;
            let until = if is_worth_it { end } else { start };
            let Some(letter) = self.added.free(start + read, until)? else {
                break;
            };
            let shapes = self.shapes.get(among.clone()).unwrap_or_default();
            let next = |shape: &Shape<'_>| shape.text.head().get(read).copied();
            let before = shapes.partition_point(|shape| next(shape) < Some(letter));
            let with = shapes.partition_point(|shape| next(shape) <= Some(letter));
            among = among.start + before..among.start + with;
        }
        Some(())
    }

    /// Whether to read on at a place for these shapes, which begin with the `read` letters that stand
    /// there. Not for none of them. And each time that 1, 2, 4, 8 and so on letters were read and no
    /// more shapes are left than that, each is asked whether it waits for a text that can stand here and
    /// has room up to the end of its writing: a step for each, so asking is no more work than reading
    /// was. A page that puts a pasted log back writes the same line a thousand times, and the log could
    /// begin at each of them if the writing were long enough. `None` when the steps do not pay for it.
    fn is_worth_reading(
        &mut self,
        among: &Range<usize>,
        read: usize,
        room: Range<At>,
    ) -> Option<bool> {
        let shapes = self.shapes.get(among.clone()).unwrap_or_default();
        if shapes.is_empty() || !read.is_power_of_two() || shapes.len() > read {
            return Some(!shapes.is_empty());
        }
        self.added.steps.pay(shapes.len())?;
        let has_room = |shape: &Shape<'_>| {
            shape.can_stand_at(room.start) > 0 && shape.text.letters.len() <= room.letters()
        };
        Some(shapes.iter().any(has_room))
    }

    /// The places where texts that are waited for can stand now, up to as many as are weighed at once.
    /// Fewer when that has taken too long.
    fn places(&mut self) -> Vec<Place> {
        let mut places = Vec::new();
        // The writing that `start` is in, and where it ends: the next one begins there.
        let (mut writing, mut end) = (0, At(0));
        for start in (0..self.added.end().0).map(At) {
            if self.added.steps.pay(1).is_none() {
                break;
            }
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

    /// The places where a text begins, each with the nearest of its ends, and of each shape at how many
    /// places its letters begin. The ends of a text that begins at a letter come one after the other,
    /// the nearest first.
    fn begins<'p>(&self, places: &'p [Place]) -> (Vec<&'p Place>, Vec<usize>) {
        let begins = |place: &Place| (place.shape, place.letters.start);
        let ends = places.chunk_by(|one, other| begins(one) == begins(other));
        let nearest: Vec<&Place> = ends.filter_map(<[Place]>::first).collect();
        let mut many = vec![0_usize; self.shapes.len()];
        for place in &nearest {
            if let Some(many) = many.get_mut(place.shape.0) {
                *many += 1;
            }
        }
        (nearest, many)
    }

    /// Those of the places at which a text stands for certain: its letters begin at no more places than
    /// there are texts of them. A text can end in more than one way where it begins, if a stretch that has
    /// gone from it reads like the letters behind it. That is one place, and the text is taken without the
    /// stretch: the letters are left for what is looked at next. A letter alone can be found in many
    /// words, and then it is not known which one it is before the words are told what they are.
    fn certain(&self, nearest: Vec<&Place>, many: &[usize]) -> Vec<Place> {
        let is_certain = |place: &&Place| {
            let texts = self.shapes.get(place.shape.0).map(|shape| shape.open.len());
            many.get(place.shape.0) <= texts.as_ref()
        };
        nearest.into_iter().filter(is_certain).cloned().collect()
    }

    /// Whether texts are waited for whose letters begin at none of the places.
    fn is_one_nowhere(&self, many: &[usize]) -> bool {
        let shapes = self.shapes.iter().zip(many);
        shapes
            .into_iter()
            .any(|(shape, many)| *many == 0 && !shape.open.is_empty())
    }

    /// The places to decide about now: those that are certain, if there are any. `None` when all texts
    /// are wanted and one of them stands nowhere. Neither is known while there are more places than are
    /// weighed at once.
    fn places_now(&mut self) -> Option<Vec<Place>> {
        let places = self.places();
        if places.len() >= MOST_PLACES {
            return Some(places);
        }
        let (nearest, many) = self.begins(&places);
        if self.wanted == Wanted::All && self.is_one_nowhere(&many) {
            return None;
        }
        let certain = self.certain(nearest, &many);
        Some(if certain.is_empty() { places } else { certain })
    }

    /// Looks once at all that was added. Returns whether there is reason to do so again: a text was found
    /// and more are waited for.
    fn look(&mut self) -> bool {
        // Each shape is asked once more what it waits for.
        if self.added.steps.pay(self.shapes.len()).is_none() {
            return false;
        }
        let Some(places) = self.places_now() else {
            return false;
        };
        let shapes = &self.shapes;
        let texts = |place: &Place| {
            let shape = shapes.get(place.shape.0);
            shape.map_or(0, |shape| shape.can_stand_at(place.letters.start))
        };
        let before = self.found.len();
        let taken = most_letters(places, texts, &mut self.added.steps);
        for place in taken.into_iter().rev() {
            let (start, steps) = (place.letters.start, &mut self.added.steps);
            let shape = self.shapes.get_mut(place.shape.0);
            let Some(text) = shape.and_then(|shape| shape.take(start, steps)) else {
                continue;
            };
            self.added.count(&place.letters);
            self.found.push(text);
            let clocks = self.texts.get(text.0).map(|text| text.clocks.as_slice());
            self.added.free_own(clocks.unwrap_or_default());
        }
        let is_open = self.shapes.iter().any(|shape| !shape.open.is_empty());
        is_open && self.found.len() > before && self.added.steps.are_left()
    }
}

/// Looks for the texts of a claim, and gives what `told` reads off that and off the passages of the
/// notes. Neighbours first: each passage as one text, if any of them is several. When not all of them
/// are found so, that counts for nothing: each text is looked for by itself, with the letters as they
/// came and the steps that are left.
fn searched<T>(
    rescue: &Rescue,
    added: &[AddedText],
    notes: &[&Remains],
    told: impl FnOnce(&Search<'_>, &[Passage]) -> T,
) -> T {
    let named = rescue.sorted();
    let passages = passages_of(notes, &named);
    let look = |texts, wanted, steps| Search::done(Added::new(added, &named, steps), texts, wanted);
    let each: Vec<&Text> = passages.iter().flat_map(Passage::texts).collect();
    let mut steps = Steps::of(MOST_STEPS);
    if each.len() > passages.len() {
        let as_one = passages.iter().map(Passage::whole).collect();
        let search = look(as_one, Wanted::All, steps);
        if search.found.len() == passages.len() {
            return told(&search, &passages);
        }
        steps = search.added.steps;
    }
    told(&look(each, Wanted::Each, steps), &passages)
}

/// The clocks in these notes, all by the client that claims, whose letters are on the page again,
/// sorted, and how many steps that took. See the rule at the top.
pub(crate) fn arrived(
    rescue: &Rescue,
    added: &[AddedText],
    notes: &[&Remains],
) -> (Vec<Range<u64>>, usize) {
    searched(rescue, added, notes, |search, _| {
        let found = search.found.iter();
        let found = found.filter_map(|text| search.texts.get(text.0));
        let mut clocks: Vec<_> = found.flat_map(|text| text.clocks.clone()).collect();
        clocks.sort_unstable_by_key(|range: &Range<u64>| range.start);
        (clocks, search.added.steps.used())
    })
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

#[cfg(test)]
#[path = "rescued/work_tests.rs"]
mod work_tests;
