//! JSON on its way to a client, a piece at a time, out of the bytes that a route has answered.
//!
//! The text of a page can have many megabytes, and as a tree of values twenty times as many. So nothing is
//! ever made of an answer but the piece that is sent next, and what waits for a slow client is the bytes alone.
//!
//! Every object has its fields in the order of their names, whatever order a route writes them in.

use std::ops::Range;

use axum::body::Bytes;

use crate::text::show;

/// About how much is written at once.
const PIECE: usize = 32 << 10;

/// What is still to be written, the next last.
#[derive(Debug)]
enum Step {
    Sign(u8),
    /// A name with its colon, or a text, a number or a word, as it is.
    Plain(Range<usize>),
    /// The value that begins here.
    Value(usize),
    /// Whatever comes after an item of a list.
    AfterItem,
    /// An object, which ends here.
    Ended(usize),
}

/// Writes one value. It has to be [compact](is_compact) JSON: if it is not, it ends too early.
#[derive(Debug)]
pub(crate) struct Writer {
    json: Bytes,
    steps: Vec<Step>,
    /// Where the value ended that was written last.
    end: usize,
}

impl Writer {
    pub(crate) fn new(json: Bytes) -> Self {
        Self {
            json,
            steps: vec![Step::Value(0)],
            end: 0,
        }
    }

    fn go_on(&mut self, step: Step, piece: &mut Vec<u8>) -> Option<()> {
        match step {
            Step::Sign(sign) => piece.push(sign),
            Step::Plain(range) => self.plain(range, piece)?,
            Step::Value(begin) => match self.json.get(begin)? {
                b'{' => self.object(begin, piece)?,
                b'[' if self.json.get(begin + 1) == Some(&b']') => {
                    piece.extend(b"[]");
                    self.end = begin + 2;
                }
                b'[' => {
                    piece.push(b'[');
                    self.steps.extend([Step::AfterItem, Step::Value(begin + 1)]);
                }
                _ => self.plain(begin..end_of(&self.json, begin)?, piece)?,
            },
            Step::AfterItem => {
                let sign = *self.json.get(self.end)?;
                self.end += 1;
                piece.push(sign);
                if sign == b',' {
                    self.steps.extend([Step::AfterItem, Step::Value(self.end)]);
                }
            }
            Step::Ended(end) => {
                piece.push(b'}');
                self.end = end;
            }
        }
        Some(())
    }

    fn object(&mut self, begin: usize, piece: &mut Vec<u8>) -> Option<()> {
        let (mut fields, end) = fields(&self.json, begin)?;
        fields.sort_by(|one, other| self.name(one).cmp(&self.name(other)));
        piece.push(b'{');
        self.steps.push(Step::Ended(end));
        for (at, name) in fields.into_iter().enumerate().rev() {
            self.steps
                .extend([Step::Value(name.end), Step::Plain(name)]);
            if at > 0 {
                self.steps.push(Step::Sign(b','));
            }
        }
        Some(())
    }

    /// Without the quotes around it, or `ab` would come before `a`.
    fn name(&self, name: &Range<usize>) -> Option<&[u8]> {
        self.json.get(name.start + 1..name.end - 2)
    }

    /// A long text in several pieces, none of which ends within a character.
    fn plain(&mut self, range: Range<usize>, piece: &mut Vec<u8>) -> Option<()> {
        let all = self.json.get(range.clone())?;
        let mut cut = all.len().min(PIECE);
        while all.get(cut).is_some_and(|byte| byte & 0xc0 == 0x80) {
            cut -= 1;
        }
        let (now, later) = all.split_at(cut);
        show(now, |part| piece.extend(part));
        if later.is_empty() {
            self.end = range.end;
        } else {
            self.steps.push(Step::Plain(range.start + cut..range.end));
        }
        Some(())
    }
}

impl Iterator for Writer {
    type Item = Bytes;

    fn next(&mut self) -> Option<Bytes> {
        let mut piece = Vec::new();
        while piece.len() < PIECE {
            let Some(step) = self.steps.pop() else {
                break;
            };
            self.go_on(step, &mut piece)?;
        }
        (!piece.is_empty()).then(|| piece.into())
    }
}

/// The names in the object that begins here, each with its colon, after which its value begins. And where the
/// object ends.
fn fields(json: &[u8], begin: usize) -> Option<(Vec<Range<usize>>, usize)> {
    let mut fields = Vec::new();
    let mut at = begin + 1;
    while *json.get(at)? != b'}' {
        at += usize::from(json.get(at) == Some(&b','));
        let value = end_of(json, at)? + 1;
        fields.push(at..value);
        at = end_of(json, value)?;
    }
    Some((fields, at + 1))
}

/// Where the value, or the name, ends that begins here.
fn end_of(json: &[u8], begin: usize) -> Option<usize> {
    let mut depth = 0_usize;
    let mut at = begin;
    while let Some(byte) = json.get(at) {
        match (byte, depth) {
            (b',' | b':' | b'}' | b']', 0) => return Some(at),
            (b'{' | b'[', _) => depth += 1,
            (b'}' | b']', _) => depth -= 1,
            (b'"', _) => {
                at = end_of_text(json, at)?;
                continue;
            }
            _ => {}
        }
        at += 1;
    }
    (depth == 0).then_some(at)
}

/// Behind the second quote.
fn end_of_text(json: &[u8], begin: usize) -> Option<usize> {
    let mut at = begin + 1;
    loop {
        at += json.get(at..)?.iter().position(is_escaped)?;
        if json.get(at) == Some(&b'"') {
            return Some(at + 1);
        }
        // What comes after a backslash ends nothing.
        at += 2;
    }
}

/// Whether nothing stands between its signs, as `serde_json` writes it.
pub(crate) fn is_compact(json: &[u8]) -> bool {
    let mut at = 0;
    while let Some(byte) = json.get(at) {
        match byte {
            b' ' | b'\n' | b'\r' | b'\t' => return false,
            b'"' => match end_of_text(json, at) {
                Some(end) => at = end,
                None => return false,
            },
            _ => at += 1,
        }
    }
    true
}

/// How long something is once it is written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Length {
    pub(crate) plain: usize,
    /// The same as a text within JSON.
    pub(crate) as_text: usize,
}

impl Length {
    pub(crate) fn add(&mut self, json: &[u8]) {
        show(json, |part| {
            self.plain += part.len();
            self.as_text += part.len() + part.iter().filter(|byte| is_escaped(byte)).count();
        });
    }
}

/// A piece of JSON as a part of a text within JSON. There are no line breaks and the like in it.
pub(crate) fn as_text(piece: &[u8]) -> Bytes {
    let mut text = Vec::with_capacity(piece.len() + piece.len() / 4);
    for byte in piece {
        if is_escaped(byte) {
            text.push(b'\\');
        }
        text.push(*byte);
    }
    text.into()
}

fn is_escaped(byte: &u8) -> bool {
    matches!(byte, b'"' | b'\\')
}

#[cfg(test)]
#[path = "written_tests.rs"]
mod tests;
