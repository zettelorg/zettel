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

/// The changes for one page, each of them made before those that come later in the page.
pub(super) struct Changes<'a> {
    pub(super) edits: Vec<Edit>,
    pub(super) threads: &'a Threads<'a>,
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
            self.edits.push(Edit::Replace {
                parent: path.clone(),
                range: 0..element.children.len(),
                nodes: line(want, self.threads)?,
            });
            return Ok(());
        };
        let want = Wanted::of(want);
        let same = pair_others(&slots, &others, &want);
        for (have, wanted) in between(&same, others.len(), want.others.len())
            .into_iter()
            .rev()
        {
            let part = Part {
                have: (have.start, have.end),
                want: (wanted.start, wanted.end),
            };
            self.part(path, &slots, &want, &part)?;
        }
        Ok(())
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
            self.edits.push(Edit::Replace {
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
            && is_read_as_it_is(runs)
        {
            let runs = Some(runs.as_slice());
            let want = Inline::Text {
                text: want.to_owned(),
                marks: Vec::new(),
            };
            return self.text(path, &Slot { at: 0, runs }, &[want]);
        }
        self.edits.push(Edit::Replace {
            parent: path.clone(),
            range: 0..element.children.len(),
            nodes: vec![TextRun::new(want).into()],
        });
        Ok(())
    }

    /// Makes one text read as `want`, which is nothing but text.
    fn text(&mut self, path: &NodePath, slot: &Slot<'_>, want: &[Inline]) -> Result<(), ReadOnly> {
        let Some(runs) = slot.runs else {
            return self.nodes(path, slot.at..slot.at, want);
        };
        let have = slot.units();
        let text = Text::new(child(path, slot.at), runs, &have);
        let want = WantedText::of(want);
        let mut behind = (have.len(), want.units.len());
        for gap in difference(&have, &want.units).into_iter().rev() {
            self.format(&text, gap.have.end..behind.0, &want, gap.want.end)?;
            self.edits.push(Edit::ReplaceText {
                text: text.path.clone(),
                range: text.offsets(&gap.have),
                runs: want.runs(&gap.want, self.threads)?,
            });
            behind = (gap.have.start, gap.want.start);
        }
        self.format(&text, 0..behind.0, &want, 0)
    }

    /// Gives a part of a text that stays the marks of the wanted one from `from` on.
    fn format(
        &mut self,
        text: &Text<'_>,
        part: Range<usize>,
        want: &WantedText<'_>,
        from: usize,
    ) -> Result<(), ReadOnly> {
        let mut start = part.start;
        while start < part.end {
            let run = text.ends.partition_point(|end| *end <= start);
            let (piece_end, marks) = want.piece(start - part.start + from);
            let end = part.end.min(text.ends[run]);
            let end = end.min(piece_end + part.start - from);
            let changes = self.mark_changes(&text.runs[run], marks)?;
            if !changes.is_empty() {
                self.edits.push(Edit::FormatText {
                    text: text.path.clone(),
                    range: text.offsets(&(start..end)),
                    marks: changes,
                });
            }
            start = end;
        }
        Ok(())
    }

    /// What to do so that a run reads as if it had these marks. One this version does not know stays.
    fn mark_changes(
        &self,
        run: &TextRun,
        want: &[Mark],
    ) -> Result<BTreeMap<MarkName, Option<MarkValue>>, ReadOnly> {
        let have = read::marks(&run.marks);
        let mut changes = BTreeMap::new();
        for (name, value) in &run.marks {
            if read::mark(name, value).is_some_and(|mark| !want.contains(&mark)) {
                changes.insert(name.clone(), None);
            }
        }
        let new: Vec<Mark> = want
            .iter()
            .filter(|mark| !have.contains(mark))
            .cloned()
            .collect();
        for (name, value) in write_marks(&new, self.threads)? {
            changes.insert(name, Some(value));
        }
        Ok(changes)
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
    runs: &'a [TextRun],
    /// Where each run ends, in characters.
    ends: Vec<usize>,
    /// Where each character starts in UTF-16 units, and where the last one ends.
    utf16: Vec<usize>,
}

impl<'a> Text<'a> {
    fn new(path: NodePath, runs: &'a [TextRun], units: &[Unit]) -> Self {
        let mut end = 0;
        let ends = runs.iter().map(|run| {
            end += run.text.chars().count();
            end
        });
        let ends = ends.collect();
        let mut utf16 = Vec::with_capacity(units.len() + 1);
        utf16.push(0);
        let mut offset = 0;
        for (c, _) in units {
            offset += c.len_utf16();
            utf16.push(offset);
        }
        Self {
            path,
            runs,
            ends,
            utf16,
        }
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
