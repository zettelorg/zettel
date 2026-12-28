//! The texts that a browser names, as the notes know them.

use std::cmp::Reverse;
use std::ops::Range;

use zettel_doc::engine::{Remains, UnseenText};

use super::has;

/// Letters that have gone from a note between two letters of a text: before the letter with this number.
#[derive(Debug, PartialEq, Eq, Hash)]
pub(super) struct Stretch {
    pub(super) before: usize,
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
        let end = self.gone.first().map(|gone| gone.before);
        let head = end.and_then(|end| self.letters.get(..end));
        head.unwrap_or(&self.letters)
    }

    /// The last clock that a letter of it had.
    pub(super) fn last(&self) -> u64 {
        let last = self.clocks.iter().map(|range| range.end - 1).max();
        last.unwrap_or(0)
    }

    /// The letter that reads next, with the clocks of its first UTF-16 unit and its last. What has gone
    /// from the note since the letter before it stood between the two.
    fn push(&mut self, letter: char, (first, last): (u64, u64), gone: &mut Vec<char>) {
        if !gone.is_empty() {
            self.gone.push(Stretch {
                before: self.letters.len(),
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

/// Goes through a note as it read in the beginning.
#[derive(Default)]
struct NoteReader {
    texts: Vec<Text>,
    /// The text that the last letter was of, with its named range, if nothing has ended it.
    open: Option<(usize, Text)>,
    /// What has gone since the last letter of that text.
    gone: Vec<char>,
}

impl NoteReader {
    /// A letter that is waited for, of this named range or of none.
    fn left(&mut self, range: Option<usize>, letter: char, clocks: (u64, u64)) {
        let goes_on = self.open.as_ref().map(|(of, _)| *of) == range;
        if !goes_on || range.is_none() {
            self.end();
        }
        let Some(range) = range else {
            return;
        };
        let (_, text) = self.open.get_or_insert_with(|| (range, Text::default()));
        text.push(letter, clocks, &mut self.gone);
    }

    /// Something else stands here, or the note ends. What has gone behind the last letter of a text
    /// stood between no two of its letters.
    fn end(&mut self) {
        self.gone.clear();
        self.texts.extend(self.open.take().map(|(_, text)| text));
    }
}

/// The named texts of a note. A letter of two UTF-16 units belongs to a range that has both.
fn read_note(note: &Remains, named: &[Range<u64>]) -> Vec<Text> {
    let left = note.among(std::slice::from_ref(&(0..u64::MAX)));
    let mut reader = NoteReader::default();
    for (letter, first, last) in letters(note.original()) {
        if has(&left, first) && has(&left, last) {
            reader.left(range_of(named, first, last), letter, (first, last));
        } else if reader.open.is_some() {
            reader.gone.push(letter);
        }
    }
    reader.end();
    reader.texts
}

/// The named texts of these notes. Long ones come first, and of those the newest.
pub(super) fn named_texts(notes: &[&Remains], named: &[Range<u64>]) -> Vec<Text> {
    let texts = notes.iter().flat_map(|note| read_note(note, named));
    let mut texts: Vec<_> = texts.collect();
    texts.sort_by_key(|text| Reverse((text.letters.len(), text.last())));
    texts
}
