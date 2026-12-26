//! Changes inside one text of the tree.

use std::ops::Range;

use y_octo::{TextDeltaOp, XMLText};

use super::convert::{append_delta, append_run, delta_from_run};
use super::range::{boundaries, content};
use super::write::TextPart;
use crate::engine::error::EditRefusal;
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
        let len = self.content.encode_utf16().count();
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

    /// The changes, one after the other, that put `runs` in the place of `range`.
    pub(super) fn replace(
        &self,
        range: &Range<usize>,
        runs: &[TextRun],
    ) -> Result<Vec<(XMLText, Vec<TextDeltaOp>)>, EditRefusal> {
        let parts = self.part(range)?;
        if self.runs_in(range) == joined(runs) {
            return Ok(Vec::new());
        }
        let mut parts = parts.into_iter();
        let mut changes = match parts.next() {
            Some(first) => self.replace_part(range.start, first, runs),
            None => self.insert(range.start as u64, runs),
        };
        changes.extend(parts.map(|part| (part.text, delta(part.start, &[], part.len))));
        Ok(changes)
    }

    fn insert(&self, at: u64, runs: &[TextRun]) -> Vec<(XMLText, Vec<TextDeltaOp>)> {
        let mut before = 0;
        for text in &self.texts {
            let len = text.len();
            if at <= before + len {
                return vec![(text.clone(), delta(at - before, runs, 0))];
            }
            before += len;
        }
        Vec::new()
    }

    /// `at` is where `part` begins in the whole line.
    fn replace_part(
        &self,
        at: usize,
        part: TextPart,
        runs: &[TextRun],
    ) -> Vec<(XMLText, Vec<TextDeltaOp>)> {
        let first = self.first_character(at);
        if first >= part.len || runs.is_empty() {
            return vec![(part.text, delta(part.start, runs, part.len))];
        }
        // What is new goes behind the first character that is deleted and before the others. So
        // whatever somebody else types at either end of them at the same time stays on its side.
        let rest = delta(part.start + first, runs, part.len - first);
        let first = delta(part.start, &[], first);
        vec![(part.text.clone(), rest), (part.text, first)]
    }

    /// The length of the character that begins there.
    fn first_character(&self, at: usize) -> u64 {
        let at = at as u64;
        let next = boundaries(&self.content).find(|boundary| *boundary > at);
        next.map_or(0, |next| next - at)
    }

    fn runs_in(&self, range: &Range<usize>) -> Vec<TextRun> {
        let mut runs = Vec::new();
        for text in &self.texts {
            append_delta(&mut runs, text.to_delta());
        }
        let mut found = Vec::new();
        let mut at = 0;
        for run in &runs {
            for character in run.text.chars() {
                if range.contains(&at) {
                    append_run(&mut found, character.encode_utf8(&mut [0; 4]), &run.marks);
                }
                at += character.len_utf16();
            }
        }
        found
    }
}

/// The same with no two neighbours that have the same marks.
fn joined(runs: &[TextRun]) -> Vec<TextRun> {
    let mut joined = Vec::new();
    for run in runs {
        append_run(&mut joined, &run.text, &run.marks);
    }
    joined
}

fn delta(retain: u64, runs: &[TextRun], delete: u64) -> Vec<TextDeltaOp> {
    let retain = (retain > 0).then_some(TextDeltaOp::Retain {
        retain,
        format: None,
    });
    let delete = (delete > 0).then_some(TextDeltaOp::Delete { delete });
    let runs = runs.iter().filter(|run| !run.text.is_empty());
    let inserts = runs.map(delta_from_run);
    retain.into_iter().chain(inserts).chain(delete).collect()
}
