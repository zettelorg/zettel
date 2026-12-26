//! Puts changed Markdown into a block that has more than Markdown can say.

use std::ptr;

use zettel_api::{BlockContent, Inline, Mark, MarkdownLoss, TableCell, TableRow};

use super::Losses;
use super::spans::expressible;
use super::table::{Layout, has_header_row};
use crate::blocks::{Line, Pair, between, canonical_marks, common_sequence, lines, lines_mut};

/// `new` with what `old` has besides: the marks around the part of a line that is different, the
/// width of an image, the merged cells of a table. `plain` is `old` as Markdown shows it.
pub(super) fn merge(
    old: &BlockContent,
    plain: &BlockContent,
    new: &BlockContent,
    lost: &mut Losses,
) -> BlockContent {
    let mut merged = new.clone();
    match (old, plain, &mut merged) {
        (
            BlockContent::Callout { color: old, .. },
            BlockContent::Callout { color: plain, .. },
            BlockContent::Callout { color: new, .. },
        ) if plain == new => *new = *old,
        (
            BlockContent::Image {
                file_id: old,
                width: old_width,
                ..
            },
            _,
            BlockContent::Image {
                file_id: new,
                width,
                ..
            },
        ) => {
            if old == new {
                *width = *old_width;
            } else if old_width.is_some() {
                lost.insert(MarkdownLoss::ImageWidth);
            }
        }
        (BlockContent::Table { rows: old }, _, BlockContent::Table { rows: new }) => {
            *new = merge_tables(old, new, lost);
        }
        (_, _, _) => {}
    }
    if let (Some((_, old)), Some((_, new))) = (old.as_line(), new.as_line())
        && let Some(line) = lines_mut(&mut merged).into_iter().next()
    {
        *line = merge_lines(old, new, lost);
    }
    merged
}

/// One character with its marks, or something else in a line.
#[derive(Clone, Copy)]
enum Unit<'a> {
    Char(char, &'a [Mark]),
    Other(&'a Inline),
}

impl<'a> Unit<'a> {
    /// Those of a line, one by one: it can have millions.
    fn all_of(line: &'a [Inline]) -> impl DoubleEndedIterator<Item = Self> + Clone {
        line.iter().flat_map(|inline| {
            let (text, marks, other) = match inline {
                Inline::Text { text, marks } => (text.as_str(), marks.as_slice(), None),
                Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => {
                    ("", &[][..], Some(Self::Other(inline)))
                }
            };
            text.chars().map(|c| Self::Char(c, marks)).chain(other)
        })
    }

    fn marks(self) -> &'a [Mark] {
        match self {
            Self::Char(_, marks) => marks,
            Self::Other(_) => &[],
        }
    }

    /// Whether both are the same in Markdown.
    fn looks_like(self, other: Self) -> bool {
        match (self, other) {
            (Self::Char(a, a_marks), Self::Char(b, b_marks)) => {
                let shown = |mark: &&Mark| !is_extra(mark);
                a == b
                    && a_marks
                        .iter()
                        .filter(shown)
                        .eq(b_marks.iter().filter(shown))
            }
            (
                Self::Other(Inline::Mention { user_id: a, .. }),
                Self::Other(Inline::Mention { user_id: b, .. }),
            ) => a == b,
            (Self::Other(a), Self::Other(b)) => a == b,
            (Self::Char(..), Self::Other(_)) | (Self::Other(_), Self::Char(..)) => false,
        }
    }
}

/// Whether Markdown has no such mark.
fn is_extra(mark: &Mark) -> bool {
    loss_of(mark).is_some()
}

pub(super) fn loss_of(mark: &Mark) -> Option<MarkdownLoss> {
    match mark {
        Mark::Color { .. } => Some(MarkdownLoss::Color),
        Mark::Comment { .. } => Some(MarkdownLoss::Comment),
        Mark::Bold
        | Mark::Italic
        | Mark::Underline
        | Mark::Strike
        | Mark::Code
        | Mark::Link { .. } => None,
    }
}

/// The beginning and the end that both lines have stay as they are. What is new between them gets
/// the colours and comments that go on from one side of it to the other.
fn merge_lines(old: &[Inline], new: &[Inline], lost: &mut Losses) -> Vec<Inline> {
    let (old, new) = (Unit::all_of(old), Unit::all_of(new));
    let (old_length, new_length) = (old.clone().count(), new.clone().count());
    let looks_like = |(old, new): &(Unit<'_>, Unit<'_>)| old.looks_like(*new);
    let top = old.clone().zip(new.clone()).take_while(looks_like).count();
    let room = old_length.min(new_length) - top;
    let from_bottom = old.clone().rev().zip(new.clone().rev()).take(room);
    let bottom = from_bottom.take_while(looks_like).count();

    let mut before = old.clone().take(top);
    let mut after = old.clone().skip(old_length - bottom);
    let gone = old.clone().skip(top).take(old_length - bottom - top);
    let mut going_on: Vec<&Mark> = Vec::new();
    if let (Some(before), Some(after)) = (before.clone().last(), after.clone().next()) {
        let extras = before.marks().iter().filter(|mark| is_extra(mark));
        going_on.extend(extras.filter(|mark| after.marks().contains(mark)));
    }
    for unit in gone.clone().filter(|unit| matches!(unit, Unit::Char(..))) {
        going_on.retain(|mark| unit.marks().contains(mark));
    }
    for mark in gone.flat_map(Unit::marks) {
        if !going_on.contains(&mark) {
            lost.extend(loss_of(mark));
        }
    }

    let mut line = Line::default();
    push(&mut line, &mut before, &[]);
    let changed = new_length - bottom - top;
    push(&mut line, &mut new.skip(top).take(changed), &going_on);
    push(&mut line, &mut after, &[]);
    line.finish()
}

/// Adds units to a line, with `further` marks on all characters.
fn push<'a>(line: &mut Line, units: &mut dyn Iterator<Item = Unit<'a>>, further: &[&Mark]) {
    // Characters that have the same marks go in together.
    let mut text = String::new();
    let mut marks: &[Mark] = &[];
    let flush = |line: &mut Line, text: &mut String, marks: &[Mark]| {
        let marks = marks.iter().chain(further.iter().copied()).cloned();
        line.push_text(text, &canonical_marks(marks.collect()));
        text.clear();
    };
    for unit in units {
        match unit {
            Unit::Char(c, of_char) => {
                if !ptr::eq(marks, of_char) {
                    flush(line, &mut text, marks);
                    marks = of_char;
                }
                text.push(c);
            }
            Unit::Other(inline) => {
                flush(line, &mut text, marks);
                line.push(inline.clone());
            }
        }
    }
    flush(line, &mut text, marks);
}

/// The text of a line as Markdown shows it.
pub(super) fn plain_line(line: &[Inline]) -> Vec<Inline> {
    let mut line = expressible(line, &mut Losses::new());
    for inline in &mut line {
        if let Inline::Mention { id, .. } = inline {
            *id = None;
        }
    }
    line
}

/// Everything that Markdown cannot say about the text in a block.
pub(super) fn add_losses_of_text(content: &BlockContent, lost: &mut Losses) {
    for line in lines(content) {
        expressible(line, lost);
    }
}

fn merge_tables(old: &[TableRow], new: &[TableRow], lost: &mut Losses) -> Vec<TableRow> {
    // It has been written already, so it is not too large.
    let Some(layout) = Layout::of(old, usize::MAX) else {
        return new.to_vec();
    };
    if !layout.is_plain && keeps_layout(&layout, new) {
        return merge_cells(old, &layout, new, lost);
    }
    if !layout.is_plain {
        lost.insert(MarkdownLoss::TableLayout);
    }
    let source = |row: usize, column: usize| -> Option<&TableCell> {
        let index = (*layout.rows.get(row)?.get(column)?)?;
        old.get(row)?.cells.get(index)
    };
    let mut row_of: Vec<Option<usize>> = vec![None; new.len()];
    for pair in pair_rows(old, &layout, new) {
        row_of[pair.want] = Some(pair.have);
    }
    let has_usual_headers = has_header_row(old);
    let mut merged = new.to_vec();
    for (row, old_row) in merged.iter_mut().zip(&row_of) {
        let Some(old_row) = *old_row else {
            continue;
        };
        for (column, cell) in row.cells.iter_mut().enumerate() {
            if let Some(old) = source(old_row, column) {
                cell.text = merge_lines(&old.text, &cell.text, lost);
                if !has_usual_headers {
                    cell.kind = old.kind;
                }
            }
        }
    }
    add_losses_of_cells(old, &layout, new, &row_of, lost);
    merged
}

/// Adds what cells had that are gone: those of old rows that no new one comes from, by `row_of`, and
/// of rows that are shorter now.
fn add_losses_of_cells(
    old: &[TableRow],
    layout: &Layout,
    new: &[TableRow],
    row_of: &[Option<usize>],
    lost: &mut Losses,
) {
    let mut kept = vec![0; old.len()];
    for (new_row, old_row) in new.iter().zip(row_of) {
        if let Some(kept) = old_row.and_then(|row| kept.get_mut(row)) {
            *kept = new_row.cells.len();
        }
    }
    for ((row, columns), kept) in old.iter().zip(&layout.rows).zip(kept) {
        let gone = columns.iter().skip(kept).flatten();
        for cell in gone.filter_map(|index| row.cells.get(*index)) {
            expressible(&cell.text, lost);
        }
    }
}

/// Whether the new table has the cells of the old one, and nothing where one is merged into another.
fn keeps_layout(layout: &Layout, new: &[TableRow]) -> bool {
    layout.rows.len() == new.len()
        && layout.rows.iter().zip(new).all(|(old, new)| {
            let mut cells = old.iter().zip(&new.cells);
            old.len() == new.cells.len()
                && cells.all(|(index, cell)| index.is_some() || cell.text.is_empty())
        })
}

/// The old table with the text of the new one.
fn merge_cells(
    old: &[TableRow],
    layout: &Layout,
    new: &[TableRow],
    lost: &mut Losses,
) -> Vec<TableRow> {
    let mut merged = old.to_vec();
    for ((row, columns), new) in merged.iter_mut().zip(&layout.rows).zip(new) {
        for (index, new) in columns.iter().zip(&new.cells) {
            if let Some(cell) = index.and_then(|index| row.cells.get_mut(index)) {
                cell.text = merge_lines(&cell.text, &new.text, lost);
            }
        }
    }
    merged
}

/// Which row is which: the same ones, and between those one after the other.
fn pair_rows(old: &[TableRow], layout: &Layout, new: &[TableRow]) -> Vec<Pair> {
    let old_text = |(row, columns): (&TableRow, &Vec<Option<usize>>)| -> Vec<Vec<Inline>> {
        let cell = |index: &Option<usize>| index.and_then(|index| row.cells.get(index));
        let cells = columns.iter().map(cell);
        cells
            .map(|cell| cell.map_or(Vec::new(), |cell| plain_line(&cell.text)))
            .collect()
    };
    let old: Vec<_> = old.iter().zip(&layout.rows).map(old_text).collect();
    let new_text =
        |row: &TableRow| -> Vec<_> { row.cells.iter().map(|cell| cell.text.clone()).collect() };
    let new: Vec<_> = new.iter().map(new_text).collect();

    let mut pairs = common_sequence(&old, &new);
    for (have, want) in between(&pairs, old.len(), new.len()) {
        pairs.extend(have.zip(want).map(|(have, want)| Pair { have, want }));
    }
    pairs
}
