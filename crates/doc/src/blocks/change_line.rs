//! Changes a line of text where it is different, and nowhere else.
//!
//! Whoever types in the same line at that moment keeps what they type, in its place.

use std::collections::BTreeMap;
use std::ops::Range;

use zettel_api::{Inline, Mark};

use super::difference::{Unit, difference};
use super::read;
use super::sequence::{Pair, best_pairs, between, common_sequence};
use super::write::{ReadOnly, Threads, line, write_marks};
use crate::engine::{Edit, Element, MarkName, MarkValue, Node, NodePath, TextRun};

/// The work that all changes of a page may take the engine: about half a second, while nobody can
/// type. A step is one block, row, cell or break that it goes past to get to a change.
pub(super) const MAX_STEPS: usize = 10_000_000;

/// How many characters it gets past in the time of a step.
const CHARS_PER_STEP: usize = 8;

/// The steps for one mark on a piece of a text. It is mostly the memory: every change copies those of
/// its text.
const STEPS_PER_MARK: usize = 64;

/// How many marks the changes of a page may switch on and off within texts. In a place that has marks,
/// each new piece switches off those that it does not have, and on again behind it. A few kilobytes of
/// Markdown inside of thousands of comments would fill the document.
const MAX_SWITCHES: usize = 100_000;

/// The changes for one page, the last ones in it first, so that none moves what the next is about.
pub(super) struct Changes<'a> {
    pub(super) edits: Vec<Edit>,
    pub(super) threads: &'a Threads<'a>,
    /// What they take.
    pub(super) steps: usize,
    /// How much there is beside the next change, which the engine has to go past.
    pub(super) around: usize,
    /// How many marks they can still switch.
    switches: usize,
    /// How many the pieces of text in them can still have, as long as one change could do for many.
    marks: usize,
}

impl<'a> Changes<'a> {
    pub(super) fn new(threads: &'a Threads<'a>, around: usize) -> Self {
        Self {
            edits: Vec::new(),
            threads,
            steps: 0,
            around,
            switches: MAX_SWITCHES,
            marks: MAX_SWITCHES,
        }
    }

    pub(super) fn push(&mut self, edit: Edit) {
        self.steps = self.steps.saturating_add(self.around);
        self.edits.push(edit);
    }

    /// Makes changes inside of something with `inside` children.
    pub(super) fn within<T>(
        &mut self,
        inside: usize,
        change: impl FnOnce(&mut Self) -> Result<T, ReadOnly>,
    ) -> Result<T, ReadOnly> {
        let around = self.around;
        self.around += inside;
        let changed = change(self);
        self.around = around;
        changed
    }
}

/// One text of a line in the document. A line has one before, between and after its breaks, mentions
/// and page links.
struct Slot<'a> {
    /// The index of its node among the children, or where it would be.
    at: usize,
    runs: Option<&'a [TextRun]>,
}

impl Slot<'_> {
    /// The index behind it.
    fn end(&self) -> usize {
        self.at + usize::from(self.runs.is_some())
    }

    fn runs(&self) -> &[TextRun] {
        self.runs.unwrap_or_default()
    }

    fn units(&self) -> Vec<Unit> {
        let chars = self.runs().iter().flat_map(|run| run.text.chars());
        chars.map(|c| (c, 0)).collect()
    }
}

/// Whether an editor accepts a block of code: it can have text and nothing else, and no marks on that,
/// not even some that this version does not know. An editor that opens a page with another deletes the
/// whole block.
pub(super) fn is_sound_code(code: &Element) -> bool {
    code.children.iter().all(|node| match node {
        Node::Text(runs) => runs.iter().all(|run| run.marks.is_empty()),
        Node::Element(_) | Node::Foreign => false,
    })
}

/// The path to a child of the node at `path`.
pub(super) fn child(path: &NodePath, index: usize) -> NodePath {
    let mut path = path.clone();
    path.0.push(index);
    path
}

/// The texts of a line and what is between them, or `None` if there is something in it that no editor
/// writes, or that is read as something else.
fn slots(element: &Element) -> Option<(Vec<Slot<'_>>, Vec<Inline>)> {
    let mut slots = vec![Slot { at: 0, runs: None }];
    let mut others = Vec::new();
    for (index, node) in element.children.iter().enumerate() {
        match node {
            Node::Text(runs) => {
                let mut chars = runs.iter().flat_map(|run| run.text.chars());
                let slot = slots.last_mut().filter(|slot| slot.runs.is_none())?;
                slot.runs = Some(runs);
                if chars.any(|c| matches!(c, '\0' | '\r' | '\n')) {
                    return None;
                }
            }
            Node::Element(other) if other.children.is_empty() => {
                others.push(read::inline(other)?);
                slots.push(Slot {
                    at: index + 1,
                    runs: None,
                });
            }
            Node::Element(_) | Node::Foreign => return None,
        }
    }
    Some((slots, others))
}

/// The texts of a wanted line, as many as it has places for one, and what is between them.
struct Wanted<'a> {
    line: &'a [Inline],
    /// The places of what is not text.
    others: Vec<usize>,
}

impl<'a> Wanted<'a> {
    fn of(line: &'a [Inline]) -> Self {
        let is_other = |(_, inline): &(usize, &Inline)| !matches!(inline, Inline::Text { .. });
        let others = line.iter().enumerate().filter(is_other);
        let others = others.map(|(place, _)| place).collect();
        Self { line, others }
    }

    /// Where a text is in the line.
    fn place(&self, slot: usize) -> Range<usize> {
        let start = slot
            .checked_sub(1)
            .and_then(|before| self.others.get(before));
        let end = self.others.get(slot).copied().unwrap_or(self.line.len());
        start.map_or(0, |before| before + 1)..end
    }

    fn text(&self, slot: usize) -> &'a [Inline] {
        &self.line[self.place(slot)]
    }

    fn other(&self, index: usize) -> &'a Inline {
        &self.line[self.others[index]]
    }
}

fn units_of(text: &[Inline]) -> Vec<Unit> {
    let texts = text.iter().filter_map(|inline| match inline {
        Inline::Text { text, .. } => Some(text),
        Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => None,
    });
    texts
        .flat_map(|text| text.chars())
        .map(|c| (c, 0))
        .collect()
}

/// A part of a line whose breaks and mentions are other ones, between two that stay. Both numbers of a
/// range are those of a text.
struct Part {
    have: (usize, usize),
    want: (usize, usize),
}

impl Changes<'_> {
    /// Makes the line in `element`, at `path`, read as `want`.
    pub(super) fn line(
        &mut self,
        path: &NodePath,
        element: &Element,
        want: &[Inline],
    ) -> Result<(), ReadOnly> {
        let Some((slots, others)) = slots(element) else {
            self.push(Edit::Replace {
                parent: path.clone(),
                range: 0..element.children.len(),
                nodes: line(want, self.threads)?,
            });
            return Ok(());
        };
        let want = Wanted::of(want);
        let same = pair_others(&slots, &others, &want);
        let parts = between(&same, others.len(), want.others.len());
        self.within(element.children.len(), |changes| {
            for (have, wanted) in parts.into_iter().rev() {
                let part = Part {
                    have: (have.start, have.end),
                    want: (wanted.start, wanted.end),
                };
                changes.part(path, &slots, &want, &part)?;
            }
            Ok(())
        })
    }

    /// The texts at both ends of the part stay and are changed, one of them if there is only one on one
    /// side: the one of which more is the same.
    fn part(
        &mut self,
        path: &NodePath,
        slots: &[Slot<'_>],
        want: &Wanted<'_>,
        part: &Part,
    ) -> Result<(), ReadOnly> {
        let (first, last) = (&slots[part.have.0], &slots[part.have.1]);
        let (from, to) = (want.place(part.want.0), want.place(part.want.1));
        if part.have.0 == part.have.1 && part.want.0 == part.want.1 {
            return self.text(path, first, &want.line[from]);
        }
        if part.have.0 != part.have.1 && part.want.0 != part.want.1 {
            self.text(path, last, &want.line[to.clone()])?;
            self.nodes(path, first.end()..last.at, &want.line[from.end..to.start])?;
            return self.text(path, first, &want.line[from]);
        }
        let same = |slot: &Slot<'_>, text: &Range<usize>| {
            let (have, want) = (slot.units(), units_of(&want.line[text.clone()]));
            let is_same = |(a, b): &(&Unit, &Unit)| a == b;
            let top = have.iter().zip(&want).take_while(is_same).count();
            let from_bottom = have.iter().rev().zip(want.iter().rev());
            (top, from_bottom.take_while(is_same).count())
        };
        let (top, _) = same(first, &from);
        let (_, bottom) = same(last, &to);
        if top >= bottom {
            self.nodes(path, first.end()..last.end(), &want.line[from.end..to.end])?;
            self.text(path, first, &want.line[from])
        } else {
            self.text(path, last, &want.line[to.clone()])?;
            self.nodes(path, first.at..last.at, &want.line[from.start..to.start])
        }
    }

    /// Puts something in the place of whole nodes.
    fn nodes(
        &mut self,
        path: &NodePath,
        range: Range<usize>,
        want: &[Inline],
    ) -> Result<(), ReadOnly> {
        let nodes = line(want, self.threads)?;
        if !range.is_empty() || !nodes.is_empty() {
            self.push(Edit::Replace {
                parent: path.clone(),
                range,
                nodes,
            });
        }
        Ok(())
    }

    /// Makes the block of code in `element`, at `path`, have this text.
    pub(super) fn code(
        &mut self,
        path: &NodePath,
        element: &Element,
        want: &str,
    ) -> Result<(), ReadOnly> {
        let is_read_as_it_is = |runs: &[TextRun]| {
            let mut chars = runs.iter().flat_map(|run| run.text.chars());
            !chars.any(|c| matches!(c, '\0' | '\r'))
        };
        if let [Node::Text(runs)] = element.children.as_slice()
            && is_sound_code(element)
            && is_read_as_it_is(runs)
        {
            let runs = Some(runs.as_slice());
            let want = Inline::Text {
                text: want.to_owned(),
                marks: Vec::new(),
            };
            return self.text(path, &Slot { at: 0, runs }, &[want]);
        }
        self.push(Edit::Replace {
            parent: path.clone(),
            range: 0..element.children.len(),
            nodes: vec![TextRun::new(want).into()],
        });
        Ok(())
    }

    /// Makes one text read as `want`, which is nothing but text.
    fn text(
        &mut self,
        path: &NodePath,
        slot: &Slot<'_>,
        wanted: &[Inline],
    ) -> Result<(), ReadOnly> {
        let Some(runs) = slot.runs else {
            return self.nodes(path, slot.at..slot.at, wanted);
        };
        let have = slot.units();
        let text = Text::new(child(path, slot.at), runs, &have);
        let want = WantedText::of(wanted);
        let mut parts = self.affordable(&text, &want, parts(&text, &have, &want));
        // Each new piece has all of its marks, and many of them can have the same.
        let marks = parts.iter().map(|part| want.marks_in(&part.want)).sum();
        if !take(&mut self.marks, marks) {
            parts = in_one(parts);
        }
        let switches = |parts: &[TextPart]| {
            let switches = parts.iter().map(|part| text.switches(part, &want));
            switches.sum::<usize>()
        };
        if !take(&mut self.switches, switches(&parts)) {
            parts = in_one(parts);
            if !take(&mut self.switches, switches(&parts)) {
                // A new text has nothing to switch off.
                return self.nodes(path, slot.at..slot.end(), wanted);
            }
        }
        for part in parts.into_iter().rev() {
            let range = text.offsets(&part.have);
            let path = text.path.clone();
            self.push(if part.is_text_same {
                let (_, _, run) = text.run(part.have.start);
                let (_, marks) = want.piece(part.want.start);
                Edit::FormatText {
                    text: path,
                    range,
                    marks: self.mark_changes(run, marks)?,
                }
            } else {
                Edit::ReplaceText {
                    text: path,
                    range,
                    runs: want.runs(&part.want, self.threads)?,
                }
            });
        }
        Ok(())
    }

    /// The parts, or one that covers them all if they would take too long one by one. Counts the steps.
    fn affordable(
        &mut self,
        text: &Text<'_>,
        want: &WantedText<'_>,
        mut parts: Vec<TextPart>,
    ) -> Vec<TextPart> {
        let length = text.utf16.len().max(want.units.len()) / CHARS_PER_STEP;
        let marks = text.marks().max(want.marks());
        let marks = marks.saturating_mul(STEPS_PER_MARK);
        let each = self.around.saturating_add(length).saturating_add(marks);
        let steps = parts.len().saturating_mul(each);
        if steps > MAX_STEPS.saturating_sub(self.steps) {
            parts = in_one(parts);
        }
        let steps = parts.len().saturating_mul(length);
        self.steps = self.steps.saturating_add(steps);
        parts
    }

    /// What to do so that a run reads as if it had these marks. One this version does not know stays.
    fn mark_changes(
        &self,
        run: &TextRun,
        want: &[Mark],
    ) -> Result<BTreeMap<MarkName, Option<MarkValue>>, ReadOnly> {
        // Both are in order.
        let have = read::marks(&run.marks);
        let mut changes = BTreeMap::new();
        for (name, value) in &run.marks {
            let mark = read::mark(name, value);
            if mark.is_some_and(|mark| want.binary_search(&mark).is_err()) {
                changes.insert(name.clone(), None);
            }
        }
        let new = want.iter().filter(|mark| have.binary_search(mark).is_err());
        let new: Vec<Mark> = new.cloned().collect();
        for (name, value) in write_marks(&new, self.threads)? {
            changes.insert(name, Some(value));
        }
        Ok(changes)
    }
}

/// A part of a text that is different.
struct TextPart {
    have: Range<usize>,
    want: Range<usize>,
    /// Whether it only has other marks.
    is_text_same: bool,
}

/// How many marks only one of two texts has. Both are in order.
fn different(a: &[Mark], b: &[Mark]) -> usize {
    if a == b {
        return 0;
    }
    let both = a
        .iter()
        .filter(|mark| b.binary_search(mark).is_ok())
        .count();
    a.len() + b.len() - 2 * both
}

/// Uses up some of what is left, or says that it is not enough.
fn take(left: &mut usize, some: usize) -> bool {
    let rest = left.checked_sub(some);
    *left = rest.unwrap_or(*left);
    rest.is_some()
}

/// One part from the first to the last.
fn in_one(parts: Vec<TextPart>) -> Vec<TextPart> {
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return parts;
    };
    vec![TextPart {
        have: first.have.start..last.have.end,
        want: first.want.start..last.want.end,
        is_text_same: false,
    }]
}

/// Where a text is different, in order.
fn parts(text: &Text<'_>, have: &[Unit], want: &WantedText<'_>) -> Vec<TextPart> {
    let mut parts = Vec::new();
    let (mut start, mut want_start) = (0, 0);
    for gap in difference(have, &want.units) {
        push_formats(&mut parts, text, start..gap.have.start, want, want_start);
        (start, want_start) = (gap.have.end, gap.want.end);
        parts.push(TextPart {
            have: gap.have,
            want: gap.want,
            is_text_same: false,
        });
    }
    push_formats(&mut parts, text, start..have.len(), want, want_start);
    parts
}

/// Adds the parts of `same`, the same text as in the wanted one from `from` on, that have other marks.
fn push_formats(
    parts: &mut Vec<TextPart>,
    text: &Text<'_>,
    same: Range<usize>,
    want: &WantedText<'_>,
    from: usize,
) {
    let mut start = same.start;
    while start < same.end {
        let place = start - same.start + from;
        let (run_end, have_marks, _) = text.run(start);
        let (piece_end, want_marks) = want.piece(place);
        let end = same.end.min(run_end).min(start + piece_end - place);
        if have_marks != want_marks {
            parts.push(TextPart {
                have: start..end,
                want: place..place + end - start,
                is_text_same: true,
            });
        }
        start = end;
    }
}

/// A text as it is wanted.
struct WantedText<'a> {
    units: Vec<Unit>,
    /// Its pieces: where each ends, and its marks.
    pieces: Vec<(usize, &'a [Mark])>,
}

impl<'a> WantedText<'a> {
    fn of(text: &'a [Inline]) -> Self {
        let mut units = Vec::new();
        let mut pieces = Vec::new();
        for inline in text {
            if let Inline::Text { text, marks } = inline {
                units.extend(text.chars().map(|c| (c, 0)));
                pieces.push((units.len(), marks.as_slice()));
            }
        }
        Self { units, pieces }
    }

    /// The marks of the character at `place`, and where the piece that has them ends.
    fn piece(&self, place: usize) -> (usize, &'a [Mark]) {
        let piece = self.pieces.partition_point(|(end, _)| *end <= place);
        let end = (self.units.len(), &[][..]);
        self.pieces.get(piece).copied().unwrap_or(end)
    }

    /// On the pieces that are at least partly in there.
    fn marks_in(&self, part: &Range<usize>) -> usize {
        let mut marks = 0;
        let mut start = part.start;
        while start < part.end {
            let (end, of_piece) = self.piece(start);
            marks += of_piece.len();
            start = end;
        }
        marks
    }

    /// On all pieces together.
    fn marks(&self) -> usize {
        self.pieces.iter().map(|(_, marks)| marks.len()).sum()
    }

    fn runs(&self, part: &Range<usize>, threads: &Threads<'_>) -> Result<Vec<TextRun>, ReadOnly> {
        let mut runs = Vec::new();
        let mut start = part.start;
        while start < part.end {
            let (end, marks) = self.piece(start);
            let end = end.min(part.end);
            runs.push(TextRun {
                text: self.units[start..end].iter().map(|(c, _)| c).collect(),
                marks: write_marks(marks, threads)?,
            });
            start = end;
        }
        Ok(runs)
    }
}

/// A text in the document.
struct Text<'a> {
    path: NodePath,
    /// Its runs: where each ends, in characters, and its marks as they are read.
    runs: Vec<(usize, Vec<Mark>, &'a TextRun)>,
    /// Where each character starts in UTF-16 units, and where the last one ends.
    utf16: Vec<usize>,
}

impl<'a> Text<'a> {
    fn new(path: NodePath, runs: &'a [TextRun], units: &[Unit]) -> Self {
        let mut end = 0;
        let runs = runs.iter().filter(|run| !run.text.is_empty()).map(|run| {
            end += run.text.chars().count();
            (end, read::marks(&run.marks), run)
        });
        let runs = runs.collect();
        let mut utf16 = Vec::with_capacity(units.len() + 1);
        utf16.push(0);
        let mut offset = 0;
        for (c, _) in units {
            offset += c.len_utf16();
            utf16.push(offset);
        }
        Self { path, runs, utf16 }
    }

    /// Where the run ends that the character at `place` is in, its marks as they are read, and itself.
    fn run(&self, place: usize) -> (usize, &[Mark], &'a TextRun) {
        let run = self.runs.partition_point(|(end, _, _)| *end <= place);
        let (end, marks, run) = &self.runs[run];
        (*end, marks, run)
    }

    /// On all runs together.
    fn marks(&self) -> usize {
        self.runs.iter().map(|(_, marks, _)| marks.len()).sum()
    }

    /// How many marks a change switches on or off: those that are different from piece to piece.
    fn switches(&self, part: &TextPart, want: &WantedText<'_>) -> usize {
        let end = self.runs.last().map_or(0, |(end, _, _)| *end);
        let marks_at = |place: usize| match place < end {
            true => self.run(place).1,
            false => &[],
        };
        let before = part.have.start.checked_sub(1).map_or(&[][..], marks_at);
        let mut switches = 0;
        let mut last = before;
        let mut start = part.want.start;
        while start < part.want.end {
            let (piece_end, marks) = want.piece(start);
            switches += different(last, marks);
            (start, last) = (piece_end, marks);
        }
        switches + different(last, marks_at(part.have.end))
    }

    fn offsets(&self, part: &Range<usize>) -> Range<usize> {
        self.utf16[part.start]..self.utf16[part.end]
    }
}

/// The most combinations of breaks and mentions that are looked at.
const MAX_COMBINATIONS: usize = 250_000;

/// Which breaks, mentions and page links stay. All breaks are the same, so those are best that stay
/// between texts that do.
fn pair_others(slots: &[Slot<'_>], others: &[Inline], want: &Wanted<'_>) -> Vec<Pair> {
    let wanted = want.others.len();
    if others.len().saturating_mul(wanted) > MAX_COMBINATIONS {
        let wanted: Vec<_> = (0..wanted).map(|index| want.other(index).clone()).collect();
        return common_sequence(others, &wanted);
    }
    let have_texts: Vec<_> = slots.iter().map(Slot::units).collect();
    let want_texts: Vec<_> = (0..=wanted).map(|slot| units_of(want.text(slot))).collect();
    best_pairs(others.len(), wanted, |a, b| {
        let same_texts = [(a, b), (a + 1, b + 1)]
            .into_iter()
            .filter(|(a, b)| have_texts[*a] == want_texts[*b]);
        (others[a] == *want.other(b)).then(|| 1 + 2 * u32::from(same_texts.count() > 0))
    })
}
