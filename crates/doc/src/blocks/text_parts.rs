//! Which parts of a text in the document are different from the wanted one.

use std::ops::Range;

use zettel_api::{Inline, Mark};

use super::difference::{Unit, difference, without_islands};
use super::read;
use super::write::{ReadOnly, Threads, write_marks};
use crate::engine::{NodePath, TextRun};

/// A part of a text that is different.
pub(super) struct TextPart {
    pub(super) have: Range<usize>,
    pub(super) want: Range<usize>,
    /// Whether it only has other marks.
    pub(super) is_text_same: bool,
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

/// One part from the first to the last.
pub(super) fn in_one(parts: Vec<TextPart>) -> Vec<TextPart> {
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
pub(super) fn parts(text: &Text<'_>, have: &[Unit], want: &WantedText<'_>) -> Vec<TextPart> {
    let mut parts = Vec::new();
    let (mut start, mut want_start) = (0, 0);
    for gap in without_islands(difference(have, &want.units)) {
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
pub(super) struct WantedText<'a> {
    pub(super) units: Vec<Unit>,
    /// Its pieces: where each ends, and its marks.
    pub(super) pieces: Vec<(usize, &'a [Mark])>,
}

impl<'a> WantedText<'a> {
    pub(super) fn of(text: &'a [Inline]) -> Self {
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
    pub(super) fn piece(&self, place: usize) -> (usize, &'a [Mark]) {
        let piece = self.pieces.partition_point(|(end, _)| *end <= place);
        let end = (self.units.len(), &[][..]);
        self.pieces.get(piece).copied().unwrap_or(end)
    }

    /// On the pieces that are at least partly in there.
    pub(super) fn marks_in(&self, part: &Range<usize>) -> usize {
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
    pub(super) fn marks(&self) -> usize {
        self.pieces.iter().map(|(_, marks)| marks.len()).sum()
    }

    pub(super) fn runs(
        &self,
        part: &Range<usize>,
        threads: &Threads<'_>,
    ) -> Result<Vec<TextRun>, ReadOnly> {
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
pub(super) struct Text<'a> {
    pub(super) path: NodePath,
    /// Its runs: where each ends, in characters, and its marks as they are read.
    pub(super) runs: Vec<(usize, Vec<Mark>, &'a TextRun)>,
    /// Where each character starts in UTF-16 units, and where the last one ends.
    pub(super) utf16: Vec<usize>,
}

impl<'a> Text<'a> {
    pub(super) fn new(path: NodePath, runs: &'a [TextRun], units: &[Unit]) -> Self {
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
    pub(super) fn run(&self, place: usize) -> (usize, &[Mark], &'a TextRun) {
        let run = self.runs.partition_point(|(end, _, _)| *end <= place);
        let (end, marks, run) = &self.runs[run];
        (*end, marks, run)
    }

    /// On all runs together.
    pub(super) fn marks(&self) -> usize {
        self.runs.iter().map(|(_, marks, _)| marks.len()).sum()
    }

    /// How many marks a change switches on or off: those that are different from piece to piece.
    pub(super) fn switches(&self, part: &TextPart, want: &WantedText<'_>) -> usize {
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

    pub(super) fn offsets(&self, part: &Range<usize>) -> Range<usize> {
        self.utf16[part.start]..self.utf16[part.end]
    }
}
