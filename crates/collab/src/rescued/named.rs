//! The texts that a browser names, as the notes know them.

use std::ops::Range;

use zettel_doc::engine::{Remains, UnseenText};

use super::has;
use super::numbers::InText;

/// Letters that have gone from a note between two letters of a text: before the letter with this number.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(super) struct Stretch {
    pub(super) before: InText,
    pub(super) letters: Vec<char>,
}

/// The letters of one named range that are waited for and stand next to each other in a note, as they
/// read, and what has gone from the note between them.
#[derive(Debug, Default)]
pub(super) struct Text {
    pub(super) letters: Vec<char>,
    pub(super) clocks: Vec<Range<u64>>,
    /// In their order. No two are before the same letter.
    pub(super) gone: Vec<Stretch>,
}

impl Text {
    /// The letters that it begins with, up to the first stretch that has gone from it: a page has
    /// these next to each other whatever it has heard of.
    pub(super) fn head(&self) -> &[char] {
        let end = self.gone.first().map(|gone| gone.before.0);
        let head = end.and_then(|end| self.letters.get(..end));
        head.unwrap_or(&self.letters)
    }

    /// The last clock that a letter of it had. Its copy is later than that: letters that were written
    /// between two of its own are no copy of it, whatever they read like.
    pub(super) fn last(&self) -> u64 {
        let last = self.clocks.iter().map(|range| range.end - 1).max();
        last.unwrap_or(0)
    }

    /// The letter that reads next, with the clocks of its first UTF-16 unit and its last. What has gone
    /// from the note since the letter before it stood between the two.
    fn push(&mut self, letter: char, (first, last): (u64, u64), gone: &mut Vec<char>) {
        if !gone.is_empty() {
            self.gone.push(Stretch {
                before: InText(self.letters.len()),
                letters: std::mem::take(gone),
            });
        }
        self.letters.push(letter);
        match self.clocks.last_mut() {
            Some(range) if range.end == first => range.end = last + 1,
            Some(_) | None => self.clocks.push(first..last + 1),
        }
    }
}

/// The letters of a text as they read, each with the clocks of its first UTF-16 unit and its last.
fn letters(text: &UnseenText) -> impl Iterator<Item = (char, u64, u64)> + '_ {
    let mut clocks = text.clocks.iter().cloned().flatten();
    text.text.chars().map_while(move |letter| {
        let first = clocks.next()?;
        let last = match letter.len_utf16() {
            1 => first,
            _ => clocks.next().unwrap_or(first),
        };
        Some((letter, first, last))
    })
}

/// The named range that a letter belongs to: the one that has both of its units. `named` is sorted, and
/// no clock is in two of its ranges.
fn range_of(named: &[Range<u64>], first: u64, last: u64) -> Option<usize> {
    let after = named.partition_point(|range| range.start <= first);
    let at = after.checked_sub(1)?;
    let range = named.get(at)?;
    (range.contains(&first) && range.contains(&last)).then_some(at)
}

/// Named letters of a note that are waited for and stand next to each other, whatever range each is of:
/// texts that are neighbours. A page that puts the note back writes them next to each other as well.
#[derive(Debug)]
pub(super) enum Passage {
    /// All of one named range: one text.
    One(Text),
    /// Of several ranges: all of them as one text, and the same letters as the texts that they are, in
    /// their order.
    Several { whole: Text, texts: Vec<Text> },
}

impl Passage {
    /// All its letters as one text.
    pub(super) fn whole(&self) -> &Text {
        match self {
            Self::One(whole) | Self::Several { whole, .. } => whole,
        }
    }

    /// The texts that it is, each of one named range.
    pub(super) fn texts(&self) -> &[Text] {
        match self {
            Self::One(text) => std::slice::from_ref(text),
            Self::Several { texts, .. } => texts,
        }
    }
}

/// Goes through a note as it read in the beginning.
#[derive(Default)]
struct NoteReader {
    texts: Vec<Text>,
    /// The text that the last letter was of, with what it is told from the next one by, if nothing has
    /// ended it.
    open: Option<(usize, Text)>,
    /// What has gone since the last letter of that text.
    gone: Vec<char>,
}

impl NoteReader {
    /// A letter that is waited for: of the text that `of` tells from others, or of none.
    fn left(&mut self, of: Option<usize>, letter: char, clocks: (u64, u64)) {
        let goes_on = self.open.as_ref().map(|(open, _)| *open) == of;
        if !goes_on || of.is_none() {
            self.end();
        }
        let Some(of) = of else {
            return;
        };
        let (_, text) = self.open.get_or_insert_with(|| (of, Text::default()));
        text.push(letter, clocks, &mut self.gone);
    }

    /// A letter that has gone from the note.
    fn gone(&mut self, letter: char) {
        if self.open.is_some() {
            self.gone.push(letter);
        }
    }

    /// Something else stands here, or the note ends. What has gone behind the last letter of a text
    /// stood between no two of its letters.
    fn end(&mut self) {
        self.gone.clear();
        self.texts.extend(self.open.take().map(|(_, text)| text));
    }

    fn ended(mut self) -> Vec<Text> {
        self.end();
        self.texts
    }
}

/// Each passage with the texts that it is. Both come in the order of the note, and a passage has the
/// letters of its texts and no others.
fn passages(whole: Vec<Text>, texts: Vec<Text>) -> Vec<Passage> {
    let mut texts = texts.into_iter();
    let passage = |whole: Text| {
        let (mut its, mut letters) = (Vec::new(), 0);
        while letters < whole.letters.len() {
            let Some(text) = texts.next() else {
                break;
            };
            letters += text.letters.len();
            its.push(text);
        }
        if its.len() > 1 {
            Passage::Several { whole, texts: its }
        } else {
            Passage::One(whole)
        }
    };
    whole.into_iter().map(passage).collect()
}

/// The named letters of a note. A letter of two UTF-16 units belongs to a range that has both, and is
/// waited for while both are.
fn read_note(note: &Remains, named: &[Range<u64>]) -> Vec<Passage> {
    let left = note.among(std::slice::from_ref(&(0..u64::MAX)));
    // Read twice at once: whatever range a letter is of, and range by range.
    let (mut together, mut by_range) = (NoteReader::default(), NoteReader::default());
    for (letter, first, last) in letters(note.original()) {
        if has(&left, first) && has(&left, last) {
            let range = range_of(named, first, last);
            together.left(range.map(|_| 0), letter, (first, last));
            by_range.left(range, letter, (first, last));
        } else {
            together.gone(letter);
            by_range.gone(letter);
        }
    }
    passages(together.ended(), by_range.ended())
}

/// The named letters of these notes, in the order of the notes and as each reads.
pub(super) fn passages_of(notes: &[&Remains], named: &[Range<u64>]) -> Vec<Passage> {
    let passages = notes.iter().flat_map(|note| read_note(note, named));
    passages.collect()
}
