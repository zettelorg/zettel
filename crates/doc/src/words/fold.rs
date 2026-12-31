//! A text as it is compared leniently, and the way back to what it was.

use std::ops::Range;

use super::excerpt::BLOCK_END;

/// One sign of a text as it is compared, and the stretch of the text that says it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Atom {
    /// `None` for what shows nothing.
    pub(super) shown: Option<char>,
    pub(super) source: Range<usize>,
}

/// Goes through a text sign by sign. Each depends on nothing before it, so the end of one is a place to begin
/// from.
#[derive(Debug, Clone)]
pub(super) struct Atoms<'a> {
    text: &'a str,
    at: usize,
}

impl<'a> Atoms<'a> {
    pub(super) fn of(text: &'a str) -> Self {
        Self { text, at: 0 }
    }
}

impl Iterator for Atoms<'_> {
    type Item = Atom;

    fn next(&mut self) -> Option<Atom> {
        let start = self.at;
        let rest = self.text.get(start..)?;
        let (c, len) = character(rest, Layers::Any)?;
        let (shown, len) = match c.is_whitespace() {
            true => space(rest),
            false => sign(c, len, rest),
        };
        self.at = start + len;
        Some(Atom {
            shown,
            source: start..self.at,
        })
    }
}

/// How often a character can have been written as another text wrote it before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Layers {
    /// Once, as Markdown: `&lt;`.
    Markdown,
    /// And that as HTML, as the line of a toggle is: `&amp;lt;`.
    Html,
    /// For whoever compares, and does not know where a text is from.
    Any,
}

impl Layers {
    /// How many names of characters can stand for one. A backslash is the Markdown of it.
    fn references(self, is_escaped: bool) -> usize {
        match (self, is_escaped) {
            (Self::Markdown, true) => 0,
            (Self::Markdown, false) | (Self::Html, true) => 1,
            (Self::Html, false) => 2,
            (Self::Any, _) => usize::MAX,
        }
    }
}

/// The character that a text begins with, however it is written, and the bytes that it takes.
pub(crate) fn character(text: &str, layers: Layers) -> Option<(char, usize)> {
    if let Some(end) = line_end(text) {
        return Some(('\n', end));
    }
    let first = text.chars().next()?;
    let (mut c, mut len) = (first, first.len_utf8());
    if let Some(after) = text.strip_prefix('\\') {
        // How Markdown breaks a line.
        if let Some(end) = line_end(after) {
            return Some(('\n', 1 + end));
        }
        if let Some(escaped) = after.chars().next().filter(char::is_ascii_punctuation) {
            (c, len) = (escaped, 2);
        }
    }
    for _ in 0..layers.references(len > first.len_utf8()) {
        let after = text.get(len..).unwrap_or_default();
        let Some((named, more)) = reference(after).filter(|_| c == '&') else {
            break;
        };
        c = named;
        len += more;
    }
    Some((c, len))
}

/// The bytes of the end of a line, if the text begins with one.
fn line_end(text: &str) -> Option<usize> {
    match text.as_bytes() {
        [b'\r', b'\n', ..] => Some(2),
        [b'\r' | b'\n', ..] => Some(1),
        _ => None,
    }
}

/// What stands behind a `&` that is the beginning of the name or the number of a character.
fn reference(after: &str) -> Option<(char, usize)> {
    const NAMES: [(&str, char); 6] = [
        ("amp;", '&'),
        ("lt;", '<'),
        ("gt;", '>'),
        ("quot;", '"'),
        ("apos;", '\''),
        ("nbsp;", '\u{a0}'),
    ];
    /// No character has more digits.
    const DIGITS: usize = 7;

    if let Some((name, c)) = NAMES.iter().find(|(name, _)| after.starts_with(name)) {
        return Some((*c, name.len()));
    }
    let number = after.strip_prefix('#')?;
    let end = number.bytes().take(DIGITS + 1).position(|b| b == b';')?;
    let digits = number.get(..end)?;
    if !digits.bytes().all(|digit| digit.is_ascii_alphanumeric()) {
        return None;
    }
    let code = match digits.strip_prefix(['x', 'X']) {
        Some(hex) => u32::from_str_radix(hex, 16),
        None => digits.parse(),
    };
    // The number 0 is no character of any text, and what stands between two blocks.
    let c = char::from_u32(code.ok()?).filter(|c| *c != BLOCK_END)?;
    Some((c, end + 2))
}

/// All the white space that a text begins with is one space, or one end of a line if there is an empty line in
/// it.
fn space(text: &str) -> (Option<char>, usize) {
    let mut len = 0;
    let mut line_ends = 0_usize;
    while let Some((c, more)) = character(text.get(len..).unwrap_or_default(), Layers::Any)
        && c.is_whitespace()
    {
        len += more;
        line_ends += usize::from(c == '\n');
    }
    let shown = if line_ends > 1 { '\n' } else { ' ' };
    (Some(shown), len)
}

/// After a sign that can be a letter or a picture: it is the picture.
const COLORFUL: char = '\u{fe0f}';

/// Whether nobody sees that a character is there.
pub(super) fn shows_nothing(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}' | COLORFUL
    )
}

/// `c`, which takes `len` bytes of `text`, as it is compared.
fn sign(c: char, mut len: usize, text: &str) -> (Option<char>, usize) {
    if shows_nothing(c) {
        return (None, len);
    }
    let after = |len: usize| text.get(len..).unwrap_or_default();
    let shown = match c {
        '.' if after(len).starts_with("..") => {
            len += 2;
            '…'
        }
        '“' | '”' | '„' | '‟' | '″' => '"',
        '‘' | '’' | '‚' | '‛' | '′' => '\'',
        '‐' | '‑' | '‒' | '–' | '—' | '―' | '−' => '-',
        other => other,
    };
    if after(len).starts_with(COLORFUL) {
        len += COLORFUL.len_utf8();
    }
    (Some(shown), len)
}

/// Words as they are compared.
pub(super) fn folded(words: &str) -> String {
    Atoms::of(words).filter_map(|atom| atom.shown).collect()
}

/// Some words, and what is before and after all that they show: white space, however it is written. Words that show
/// nothing are all before.
pub(crate) fn split_ends(words: &str) -> [&str; 3] {
    let shows = |atom: &Atom| atom.shown.is_some_and(|c| !c.is_whitespace());
    let mut shown = Atoms::of(words).filter(shows).map(|atom| atom.source);
    let first = shown.next().unwrap_or(words.len()..words.len());
    let end = shown.last().unwrap_or(first.clone()).end;
    [0..first.start, first.start..end, end..words.len()]
        .map(|part| words.get(part).unwrap_or_default())
}

/// Whether two lines say the same, but for how they are written. One without any text says nothing.
pub(super) fn is_same(one: &str, other: &str) -> bool {
    let (one, other) = (folded(one), folded(other));
    !one.trim().is_empty() && one.trim() == other.trim()
}

/// A text as it is compared, in which every stretch leads back to the one that it was made of.
#[derive(Debug)]
pub(super) struct Folded<'a> {
    text: &'a str,
    shown: String,
    /// Places in `shown` with those in `text` that they come from, so that the way back is short. Not every one:
    /// a page has as many signs as letters.
    marks: Vec<(usize, usize)>,
}

impl<'a> Folded<'a> {
    /// The bytes between two marks.
    const STEP: usize = 256;

    pub(super) fn of(text: &'a str) -> Self {
        let mut shown = String::with_capacity(text.len());
        let mut marks = Vec::new();
        let mut next = 0;
        for atom in Atoms::of(text) {
            if shown.len() >= next {
                marks.push((shown.len(), atom.source.start));
                next = shown.len() + Self::STEP;
            }
            shown.extend(atom.shown);
        }
        Self { text, shown, marks }
    }

    pub(super) fn shown(&self) -> &str {
        &self.shown
    }

    /// The stretch of the text that a stretch of [`shown`](Self::shown) comes from. It begins and ends with a
    /// sign that shows something, and has the whole of both.
    pub(super) fn source_of(&self, stretch: &Range<usize>) -> Range<usize> {
        let mark = self
            .marks
            .partition_point(|(shown, _)| *shown <= stretch.start);
        hull(self.signs_from(mark), stretch)
    }

    /// The stretch of [`shown`](Self::shown) that a stretch of the text is in, with the whole of each sign that it
    /// has a part of.
    pub(super) fn shown_of(&self, stretch: &Range<usize>) -> Range<usize> {
        let mark = self
            .marks
            .partition_point(|(_, source)| *source <= stretch.start);
        let signs = self.signs_from(mark);
        hull(signs.map(|(shown, source)| (source, shown)), stretch)
    }

    /// All signs that show something, each as it is compared and as it is written, from the last of so many marks on.
    fn signs_from(&self, marks: usize) -> impl Iterator<Item = (Range<usize>, Range<usize>)> {
        let mark = marks.checked_sub(1).and_then(|mark| self.marks.get(mark));
        let (mut end, at) = mark.copied().unwrap_or_default();
        let text = self.text;
        Atoms { text, at }.filter_map(move |atom| {
            let start = end;
            end += atom.shown?.len_utf8();
            Some((start..end, atom.source))
        })
    }
}

/// From the first to the last of the signs that have a part of `stretch`. Each comes with the side that the stretch is
/// of, and then the other one, which is wanted.
fn hull(
    signs: impl Iterator<Item = (Range<usize>, Range<usize>)>,
    stretch: &Range<usize>,
) -> Range<usize> {
    let mut inside = signs
        .skip_while(|(side, _)| side.end <= stretch.start)
        .take_while(|(side, _)| side.start < stretch.end)
        .map(|(_, other)| other);
    let first = inside.next().unwrap_or_default();
    let end = inside.last().map_or(first.end, |last| last.end);
    first.start..end
}

#[cfg(test)]
#[path = "fold_tests.rs"]
mod tests;
