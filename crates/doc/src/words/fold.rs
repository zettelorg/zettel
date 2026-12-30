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
        let (c, len) = character(rest)?;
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

/// The character that a text begins with, however it is written, and the bytes that it takes.
pub(crate) fn character(text: &str) -> Option<(char, usize)> {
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
    // The line of a toggle is written as HTML a second time: `&amp;lt;`.
    while c == '&'
        && let Some((named, more)) = reference(text.get(len..).unwrap_or_default())
    {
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
    while let Some((c, more)) = character(text.get(len..).unwrap_or_default())
        && c.is_whitespace()
    {
        len += more;
        line_ends += usize::from(c == '\n');
    }
    let shown = if line_ends > 1 { '\n' } else { ' ' };
    (Some(shown), len)
}

/// `c`, which takes `len` bytes of `text`, as it is compared.
fn sign(c: char, mut len: usize, text: &str) -> (Option<char>, usize) {
    /// After a sign that can be a letter or a picture: it is the picture.
    const COLORFUL: char = '\u{fe0f}';

    let after = |len: usize| text.get(len..).unwrap_or_default();
    let shown = match c {
        '\u{ad}' | '\u{200b}' | '\u{2060}' | '\u{feff}' | COLORFUL => return (None, len),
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
    const STEP: usize = 4096;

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
        let marks = self
            .marks
            .partition_point(|(shown, _)| *shown <= stretch.start);
        let mark = marks.checked_sub(1).and_then(|mark| self.marks.get(mark));
        let (mut shown, at) = mark.copied().unwrap_or_default();
        let mut start = at;
        for atom in (Atoms {
            text: self.text,
            at,
        }) {
            let Some(c) = atom.shown else {
                continue;
            };
            if shown == stretch.start {
                start = atom.source.start;
            }
            shown += c.len_utf8();
            if shown >= stretch.end {
                return start..atom.source.end;
            }
        }
        start..self.text.len()
    }
}

#[cfg(test)]
#[path = "fold_tests.rs"]
mod tests;
