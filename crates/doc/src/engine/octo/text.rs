//! Changes inside one text of the tree.

use std::ops::Range;

use y_octo::XMLText;

use super::convert::{append_delta, append_run};
use super::range::{boundaries, content};
use super::write::TextPart;
use super::writing::{Change, Writing, delta};
use crate::engine::error::EditRefusal;
use crate::engine::mark::Marks;
use crate::engine::tree::TextRun;

/// One text of the tree, which can be several in the document.
pub(super) struct Line {
    texts: Vec<XMLText>,
    content: String,
}

impl Line {
    pub(super) fn new(texts: Vec<XMLText>) -> Result<Self, EditRefusal> {
        let content = texts.iter().map(content).collect::<Result<_, _>>()?;
        Ok(Self { texts, content })
    }

    /// In UTF-16 units.
    pub(super) fn len(&self) -> usize {
        self.content.encode_utf16().count()
    }

    /// The parts of the texts that are in `range`, none of them empty.
    pub(super) fn part(&self, range: &Range<usize>) -> Result<Vec<TextPart>, EditRefusal> {
        self.check(range)?;
        let (from, to) = (range.start as u64, range.end as u64);
        let mut parts = Vec::new();
        let mut before = 0;
        for text in &self.texts {
            let end = before + text.len();
            let (start, stop) = (from.max(before), to.min(end));
            if start < stop {
                parts.push(TextPart {
                    text: text.clone(),
                    start: start - before,
                    len: stop - start,
                });
            }
            before = end;
        }
        Ok(parts)
    }

    fn check(&self, range: &Range<usize>) -> Result<(), EditRefusal> {
        let len = self.len();
        if range.start > range.end || range.end > len {
            return Err(EditRefusal::TextOutOfRange { len });
        }
        let is_between = |at: usize| boundaries(&self.content).any(|found| found == at as u64);
        match [range.start, range.end]
            .into_iter()
            .find(|at| !is_between(*at))
        {
            Some(at) => Err(EditRefusal::InsideCharacter { at }),
            None => Ok(()),
        }
    }

    /// The changes, one after the other, that put `runs` in the place of `range`, and roughly the
    /// bytes that they add. `None` if the text is like that already.
    pub(super) fn replace(
        &self,
        range: &Range<usize>,
        runs: &[TextRun],
    ) -> Result<Option<(Vec<Change>, usize)>, EditRefusal> {
        let parts = self.part(range)?;
        let has = self.runs();
        if is_same(&cut(&has, range), runs) {
            return Ok(None);
        }
        let new = Writing::new(runs);
        let mut parts = parts.into_iter();
        let (mut changes, at) = match parts.next() {
            Some(first) => self.replace_part(range.start, first, &new),
            None => (self.insert(range.start as u64, &new), range.start),
        };
        changes.extend(parts.map(|part| (part.text, delta(part.start, None, part.len))));
        let around = marks_before(&has, at);
        Ok(Some((changes, new.weight(around))))
    }

    fn insert(&self, at: u64, new: &Writing) -> Vec<Change> {
        let mut before = 0;
        for text in &self.texts {
            let len = text.len();
            if at <= before + len {
                return new.changes(text, at - before, 0);
            }
            before += len;
        }
        Vec::new()
    }

    /// `at` is where `part` begins in the whole line. Returns where the new text is put as well.
    fn replace_part(&self, at: usize, part: TextPart, new: &Writing) -> (Vec<Change>, usize) {
        let first = self.first_character(at);
        if first as u64 >= part.len || new.is_empty() {
            return (new.changes(&part.text, part.start, part.len), at);
        }
        // What is new goes behind the first character that is deleted and before the others. So
        // whatever somebody else types at either end of them at the same time stays on its side.
        let end = at + first;
        let first = first as u64;
        let mut changes = new.changes(&part.text, part.start + first, part.len - first);
        changes.push((part.text, delta(part.start, None, first)));
        (changes, end)
    }

    /// The length of the character that begins there.
    fn first_character(&self, at: usize) -> usize {
        let mut before = 0;
        for character in self.content.chars() {
            if before == at {
                return character.len_utf16();
            }
            before += character.len_utf16();
        }
        0
    }

    fn runs(&self) -> Vec<TextRun> {
        let mut runs = Vec::new();
        for text in &self.texts {
            append_delta(&mut runs, text.to_delta());
        }
        runs
    }
}

/// What `runs` have in a range that does not cut a character.
fn cut(runs: &[TextRun], range: &Range<usize>) -> Vec<TextRun> {
    let mut at = 0;
    let mut found = Vec::new();
    for run in runs {
        let is_in_it = |character: &char| {
            let is_in_it = range.contains(&at);
            at += character.len_utf16();
            is_in_it
        };
        let text: String = run.text.chars().filter(is_in_it).collect();
        append_run(&mut found, &text, &run.marks);
    }
    found
}

/// The marks of the character that ends there.
fn marks_before(runs: &[TextRun], at: usize) -> Option<&Marks> {
    let mut end = 0;
    let run = runs.iter().find(|run| {
        let start = end;
        end += run.text.encode_utf16().count();
        start < at && at <= end
    });
    run.map(|run| &run.marks)
}

/// Whether `runs` say the same as `joined`, in which no two neighbours have the same marks.
fn is_same(joined: &[TextRun], runs: &[TextRun]) -> bool {
    let characters =
        |runs: &[TextRun]| runs.iter().map(|run| run.text.as_str()).collect::<String>();
    if characters(joined) != characters(runs) {
        return false;
    }
    let mut new = Vec::new();
    for run in runs {
        append_run(&mut new, &run.text, &run.marks);
    }
    new == joined
}
