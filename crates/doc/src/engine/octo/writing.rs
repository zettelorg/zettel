//! Writes text with marks at a cost that follows what differs between neighbours.
//!
//! y-octo and Yjs begin and end every mark of an inserted piece around that piece. A mark that goes
//! over a thousand pieces would so begin and end a thousand times. Here all the text is inserted as
//! one piece with the marks that all of it has, and every other mark is put on once for each
//! stretch that has it.

use std::collections::BTreeMap;
use std::ops::Range;

use y_octo::{TextAttributes, TextDeltaOp, TextInsert, XMLText};

use super::convert::mark_to_any;
use crate::engine::mark::{MarkName, MarkValue, Marks};
use crate::engine::tree::TextRun;
use crate::engine::update::utf16_len;

/// A change of one text.
pub(super) type Change = (XMLText, Vec<TextDeltaOp>);

/// Text that is going to be written.
pub(super) struct Writing<'a> {
    text: String,
    /// The marks that all of it has.
    everywhere: BTreeMap<&'a MarkName, &'a MarkValue>,
    /// The others, by the stretch that each is on.
    stretches: BTreeMap<(u64, u64), Vec<(&'a MarkName, &'a MarkValue)>>,
}

impl<'a> Writing<'a> {
    pub(super) fn new(runs: &'a [TextRun]) -> Self {
        let mut found: BTreeMap<&MarkName, Vec<(Range<u64>, &MarkValue)>> = BTreeMap::new();
        let mut text = String::new();
        let mut end = 0;
        for run in runs.iter().filter(|run| !run.text.is_empty()) {
            let start = end;
            text.push_str(&run.text);
            end += utf16_len(&run.text);
            for (name, value) in &run.marks {
                let stretches = found.entry(name).or_default();
                match stretches.last_mut() {
                    Some((last, same)) if last.end == start && *same == value => last.end = end,
                    Some(_) | None => stretches.push((start..end, value)),
                }
            }
        }
        let mut writing = Self {
            text,
            everywhere: BTreeMap::new(),
            stretches: BTreeMap::new(),
        };
        for (name, stretches) in found {
            for (range, value) in stretches {
                if range == (0..end) {
                    writing.everywhere.insert(name, value);
                } else {
                    let stretch = writing.stretches.entry((range.start, range.end));
                    stretch.or_default().push((name, value));
                }
            }
        }
        writing
    }

    pub(super) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    /// Writes it at an offset in a text, and deletes as many units after it.
    pub(super) fn changes(&self, text: &XMLText, at: u64, delete: u64) -> Vec<Change> {
        let everywhere = self.everywhere.iter();
        let insert = (!self.is_empty()).then(|| TextDeltaOp::Insert {
            insert: TextInsert::Text(self.text.clone()),
            format: Some(attributes(everywhere.map(|(name, value)| (*name, *value)))),
        });
        let mut deltas = vec![delta(at, insert, delete)];
        deltas.extend(self.passes().into_iter().map(|pass| pass.delta(at)));
        let change = |delta| (text.clone(), delta);
        deltas.into_iter().map(change).collect()
    }

    /// The stretches, in as few passes over the text as they need. In one pass none overlap.
    fn passes(&self) -> Vec<Pass> {
        let mut passes: Vec<Pass> = Vec::new();
        for ((start, end), marks) in &self.stretches {
            let stretch = (*start..*end, attributes(marks.iter().copied()));
            match passes.iter_mut().find(|pass| pass.end() <= *start) {
                Some(pass) => pass.0.push(stretch),
                None => passes.push(Pass(vec![stretch])),
            }
        }
        passes
    }

    /// Roughly the bytes that it adds between characters that have the marks `around`.
    pub(super) fn weight(&self, around: Option<&Marks>) -> usize {
        // A struct where it begins and one where it ends.
        const STRUCTS: usize = 64;
        if self.is_empty() {
            return 0;
        }
        let weight = |name: &MarkName, value: &MarkValue| {
            STRUCTS + 2 * name.as_str().len() + 2 * value.weight()
        };
        // Those that the text around does not have, and those that end before it and go on after it.
        let has = |name: &MarkName, value: &MarkValue| {
            around.and_then(|marks| marks.get(name)) == Some(value)
        };
        let new = self.everywhere.iter();
        let new = new.filter(|(name, value)| !has(name, value));
        let new: usize = new.map(|(name, value)| weight(name, value)).sum();
        let ended = around.into_iter().flatten();
        let ended = ended.filter(|(name, _)| !self.everywhere.contains_key(name));
        let ended: usize = ended.map(|(name, value)| weight(name, value)).sum();
        let stretches = self.stretches.values().flatten();
        let stretches: usize = stretches.map(|(name, value)| weight(name, value)).sum();
        STRUCTS + self.text.len() + new + ended + stretches
    }
}

/// Stretches that do not overlap, one after the other.
struct Pass(Vec<(Range<u64>, TextAttributes)>);

impl Pass {
    fn end(&self) -> u64 {
        self.0.last().map_or(0, |(range, _)| range.end)
    }

    fn delta(self, at: u64) -> Vec<TextDeltaOp> {
        let mut delta = Vec::new();
        let mut end = 0;
        for (range, attributes) in self.0 {
            let before = if end == 0 {
                at + range.start
            } else {
                range.start - end
            };
            delta.extend(retain(before));
            delta.push(TextDeltaOp::Retain {
                retain: range.end - range.start,
                format: Some(attributes),
            });
            end = range.end;
        }
        delta
    }
}

fn attributes<'a>(marks: impl Iterator<Item = (&'a MarkName, &'a MarkValue)>) -> TextAttributes {
    let marks = marks.map(|(name, value)| (name.as_str().to_owned(), mark_to_any(value)));
    marks.collect()
}

fn retain(retain: u64) -> Option<TextDeltaOp> {
    let format = None;
    (retain > 0).then_some(TextDeltaOp::Retain { retain, format })
}

pub(super) fn delta(at: u64, insert: Option<TextDeltaOp>, delete: u64) -> Vec<TextDeltaOp> {
    let delete = (delete > 0).then_some(TextDeltaOp::Delete { delete });
    retain(at).into_iter().chain(insert).chain(delete).collect()
}
