//! Puts changed Markdown into a block that has more than Markdown can say.

use std::collections::HashMap;
use std::ops::Range;

use zettel_api::{BlockContent, Inline, Mark, MarkdownLoss, TableCell, TableRow};

use super::Losses;
use super::spans::expressible;
use super::table::{Layout, MAX_FILLERS, has_header_row};
use crate::blocks::{
    Gap, Line, Pair, RowTraits, Unit, best_pairs, between, canonical_marks, common_sequence,
    difference, lines_mut,
};

/// What is kept while blocks are changed, and what is not.
pub(super) struct Kept {
    pub(super) lost: Losses,
    /// How many colours and comments there can still be more than before. Each new piece of text gets
    /// all that go on around it, and so does what is left of the old one between two of them. With
    /// thousands of both they would take gigabytes, and no document could hold them.
    marks: usize,
}

impl Kept {
    pub(super) fn new(lost: Losses) -> Self {
        let marks = 50_000;
        Self { lost, marks }
    }

    /// Uses up some of them, or says that there are not enough.
    fn takes(&mut self, marks: usize) -> bool {
        let left = self.marks.checked_sub(marks);
        self.marks = left.unwrap_or(self.marks);
        left.is_some()
    }
}

/// `new` with what `old` has besides: the marks around the part of a line that is different, the
/// width of an image and where it is, what becomes of long lines of code, the height of an HTML block, the merged
/// cells of a table. `plain` is `old` as Markdown shows it.
pub(super) fn merge(
    old: &BlockContent,
    plain: &BlockContent,
    new: &BlockContent,
    kept: &mut Kept,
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
                align: old_align,
                ..
            },
            _,
            BlockContent::Image {
                file_id: new,
                width,
                align,
                ..
            },
        ) => {
            if old == new {
                *width = *old_width;
                *align = *old_align;
            }
        }
        (
            BlockContent::Code {
                long_lines: old, ..
            },
            _,
            BlockContent::Code {
                long_lines: new, ..
            },
        ) => *new = *old,
        (BlockContent::Html { height: old, .. }, _, BlockContent::Html { height: new, .. }) => {
            *new = *old
        }
        (BlockContent::Table { rows: old }, _, BlockContent::Table { rows: new }) => {
            *new = merge_tables(old, new, kept);
        }
        (_, _, _) => {}
    }
    if let (Some((_, old)), Some((_, new))) = (old.as_line(), new.as_line())
        && let Some(line) = lines_mut(&mut merged).into_iter().next()
    {
        *line = merge_lines(old, new, kept);
    }
    merged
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
        | Mark::Math
        | Mark::Link { .. } => None,
    }
}

/// What is the same in both lines stays as it is. What is new gets the colours and comments that go on
/// from one side of it to the other.
fn merge_lines(old: &[Inline], new: &[Inline], kept: &mut Kept) -> Vec<Inline> {
    let mut looks = Looks::default();
    let (old, new) = (Units::of(old, &mut looks), Units::of(new, &mut looks));
    let mut gaps = difference(&old.units, &new.units);
    let marks = gaps.iter().map(|gap| further_marks(&old, &new, gap)).sum();
    let mut has_room = kept.takes(marks);
    let mut keeps_rest = true;
    if !has_room && let (Some(first), Some(last)) = (gaps.first(), gaps.last()) {
        // What is between the differences would be pieces of its own, each with all of its marks.
        let all = Gap {
            have: first.have.start..last.have.end,
            want: first.want.start..last.want.end,
        };
        has_room = kept.takes(further_marks(&old, &new, &all));
        keeps_rest = has_room || kept.takes(old.marks_behind(&all.have));
        gaps = vec![all];
    }

    let mut line = Line::default();
    let mut end = 0;
    for gap in gaps {
        old.copy(end..gap.have.start, &mut line);
        let going_on = marks_to_keep(&old, &gap.have, has_room, &mut kept.lost);
        let before = old.look_before(&gap.have, going_on.len());
        new.copy_with(gap.want, &going_on, before, &mut line);
        end = gap.have.end;
    }
    let rest = end..old.units.len();
    if keeps_rest {
        old.copy(rest, &mut line);
    } else {
        let extras = old.runs_in(&rest).flat_map(Run::extras);
        kept.lost.extend(extras.filter_map(loss_of));
        old.copy_plain(rest, &mut line);
    }
    line.finish()
}

/// The marks that go on over a part that is changed, or none if there is no room for them. The others
/// of the part are lost.
fn marks_to_keep<'a>(
    old: &Units<'a>,
    part: &Range<usize>,
    has_room: bool,
    lost: &mut Losses,
) -> Vec<&'a Mark> {
    let mut going_on = old.going_on(part);
    if has_room && old.is_in_one_run(part) {
        return going_on;
    }
    if !has_room {
        lost.extend(going_on.drain(..).filter_map(loss_of));
    }
    for mark in old.runs_in(part).flat_map(Run::extras) {
        if going_on.binary_search(&mark).is_err() {
            lost.extend(loss_of(mark));
        }
    }
    going_on
}

/// How many colours and comments there will be more than before if a part is changed: those of each new
/// piece, and of what is left of the old one behind it. A piece that looks like the one before it
/// becomes a part of that.
fn further_marks(old: &Units<'_>, new: &Units<'_>, gap: &Gap) -> usize {
    let going_on = old.going_on(&gap.have).len();
    let before = old.look_before(&gap.have, going_on).map(|(look, _)| look);
    let mut further = 0;
    let mut is_joined = true;
    for run in new.runs_in(&gap.want) {
        is_joined = is_joined && run.is_text() && before == Some(new.units[run.place.start].1);
        if run.is_text() && !is_joined {
            further += going_on;
        }
    }
    match is_joined {
        true => further,
        false => further + old.marks_behind(&gap.have),
    }
}

/// Gives a number to everything that looks the same in Markdown.
#[derive(Default)]
struct Looks(HashMap<Inline, u32>);

impl Looks {
    fn number(&mut self, inline: &Inline) -> u32 {
        let mut look = inline.clone();
        match &mut look {
            Inline::Text { text, marks } => {
                text.clear();
                marks.retain(|mark| loss_of(mark).is_none());
            }
            Inline::Mention { id, .. } => *id = None,
            Inline::LineBreak | Inline::PageLink { .. } => {}
        }
        let next = u32::try_from(self.0.len()).unwrap_or(u32::MAX);
        *self.0.entry(look).or_insert(next)
    }
}

/// A piece of a line and where it is.
struct Run<'a> {
    place: Range<usize>,
    inline: &'a Inline,
}

impl<'a> Run<'a> {
    fn marks(&self) -> &'a [Mark] {
        match self.inline {
            Inline::Text { marks, .. } => marks,
            Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => &[],
        }
    }

    /// The marks that Markdown does not have.
    fn extras(&self) -> impl Iterator<Item = &'a Mark> + use<'a> {
        let marks = self.marks().iter();
        marks.filter(|mark| loss_of(mark).is_some())
    }

    fn is_text(&self) -> bool {
        matches!(self.inline, Inline::Text { .. })
    }
}

/// A line by its characters. Everything else in it counts as one.
struct Units<'a> {
    units: Vec<Unit>,
    runs: Vec<Run<'a>>,
}

impl<'a> Units<'a> {
    fn of(line: &'a [Inline], looks: &mut Looks) -> Self {
        let (mut units, mut runs) = (Vec::new(), Vec::new());
        for inline in line {
            let start = units.len();
            let look = looks.number(inline);
            match inline {
                Inline::Text { text, .. } => units.extend(text.chars().map(|c| (c, look))),
                Inline::LineBreak | Inline::Mention { .. } | Inline::PageLink { .. } => {
                    units.push(('\u{fffc}', look));
                }
            }
            runs.push(Run {
                place: start..units.len(),
                inline,
            });
        }
        Self { units, runs }
    }

    fn runs_in(&self, range: &Range<usize>) -> impl Iterator<Item = &Run<'a>> {
        let first = self
            .runs
            .partition_point(|run| run.place.end <= range.start);
        let end = range.end;
        let runs = self.runs.get(first..).unwrap_or_default().iter();
        runs.take_while(move |run| run.place.start < end)
    }

    fn run_at(&self, place: usize) -> Option<&Run<'a>> {
        self.runs_in(&(place..place + 1)).next()
    }

    /// Whether a part and what is on both sides of it are in the same piece.
    fn is_in_one_run(&self, part: &Range<usize>) -> bool {
        let before = part.start.checked_sub(1);
        let run = before.and_then(|place| self.run_at(place));
        run.is_some_and(|run| run.place.contains(&part.end))
    }

    /// How many colours and comments the piece has that goes on behind a part. They are there twice if it
    /// is cut in two.
    fn marks_behind(&self, part: &Range<usize>) -> usize {
        let behind = self.run_at(part.end);
        let behind = behind.filter(|run| run.place.start < part.end);
        behind.map_or(0, |run| run.extras().count())
    }

    /// The number and the marks of the piece before a part, if all colours and comments that it has go
    /// on, as `going_on` of them do. A new piece with this number becomes a part of it.
    fn look_before(&self, part: &Range<usize>, going_on: usize) -> Option<(u32, &'a [Mark])> {
        let place = part.start.checked_sub(1)?;
        let run = self.run_at(place)?;
        let is_whole = run.is_text() && run.extras().count() == going_on;
        is_whole.then(|| (self.units[place].1, run.marks()))
    }

    /// The marks that Markdown does not have and that are on both sides of a part and all over it.
    fn going_on(&self, part: &Range<usize>) -> Vec<&'a Mark> {
        let before = part.start.checked_sub(1);
        let before = before.and_then(|place| self.run_at(place));
        let (Some(before), Some(after)) = (before, self.run_at(part.end)) else {
            return Vec::new();
        };
        if self.is_in_one_run(part) {
            return before.extras().collect();
        }
        // They are in order.
        let has = |run: &Run<'_>, mark: &Mark| run.marks().binary_search(mark).is_ok();
        let mut marks: Vec<_> = before.extras().filter(|mark| has(after, mark)).collect();
        for run in self.runs_in(part).filter(|run| run.is_text()) {
            marks.retain(|mark| has(run, mark));
        }
        marks
    }

    /// Calls `add` for each piece of a part, with the text of those that are text.
    fn each(&self, part: &Range<usize>, mut add: impl FnMut(&Run<'a>, u32, Option<String>)) {
        for run in self.runs_in(part) {
            let place = run.place.start.max(part.start)..run.place.end.min(part.end);
            let units = &self.units[place];
            let look = units.first().map_or(0, |(_, look)| *look);
            let text = || units.iter().map(|(c, _)| c).collect();
            add(run, look, run.is_text().then(text));
        }
    }

    /// Adds a part to another line as it is.
    fn copy(&self, part: Range<usize>, line: &mut Line) {
        self.each(&part, |run, _, text| match text {
            Some(text) => line.push_text(&text, run.marks()),
            None => line.push(run.inline.clone()),
        });
    }

    /// The same without colours and comments.
    fn copy_plain(&self, part: Range<usize>, line: &mut Line) {
        self.each(&part, |run, _, text| match text {
            Some(text) => {
                let plain = run.marks().iter().filter(|mark| loss_of(mark).is_none());
                line.push_text(&text, &plain.cloned().collect::<Vec<_>>());
            }
            None => line.push(run.inline.clone()),
        });
    }

    /// The same with `further` marks on its text. `before` is what comes before it if a piece can become
    /// a part of that.
    fn copy_with(
        &self,
        part: Range<usize>,
        further: &[&Mark],
        before: Option<(u32, &[Mark])>,
        line: &mut Line,
    ) {
        self.each(&part, |run, look, text| {
            let Some(text) = text else {
                line.push(run.inline.clone());
                return;
            };
            if let Some((_, marks)) = before.filter(|(before, _)| *before == look) {
                line.push_text(&text, marks);
                return;
            }
            let marks = run.marks().iter().chain(further.iter().copied());
            line.push_text(&text, &canonical_marks(marks.cloned().collect()));
        });
    }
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

fn merge_tables(old: &[TableRow], new: &[TableRow], kept: &mut Kept) -> Vec<TableRow> {
    // It has been written already, so it is not too large.
    let Some(layout) = Layout::of(old, MAX_FILLERS) else {
        return new.to_vec();
    };
    if !layout.is_plain && keeps_layout(&layout, new) {
        return merge_cells(old, &layout, new, kept);
    }
    if !layout.is_plain {
        kept.lost.insert(MarkdownLoss::TableLayout);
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
    // The old row that a row which nobody knows would stand in the place of: the one behind that of the row above.
    let mut next = 0;
    for (row, old_row) in merged.iter_mut().zip(&row_of) {
        let kinds_of = old_row.unwrap_or(next.min(old.len().saturating_sub(1)));
        next = kinds_of + 1;
        for (column, cell) in row.cells.iter_mut().enumerate() {
            if let Some(old) = old_row.and_then(|row| source(row, column)) {
                cell.text = merge_lines(&old.text, &cell.text, kept);
            }
            let old = source(kinds_of, column);
            if let Some(old) = old.filter(|_| !has_usual_headers) {
                cell.kind = old.kind;
            }
        }
    }
    add_losses_of_cells(old, &layout, new, &row_of, kept);
    merged
}

/// Adds what cells had that are gone: those of old rows that no new one comes from, by `row_of`, and
/// of rows that are shorter now.
fn add_losses_of_cells(
    old: &[TableRow],
    layout: &Layout,
    new: &[TableRow],
    row_of: &[Option<usize>],
    kept: &mut Kept,
) {
    let mut lengths = vec![0; old.len()];
    for (new_row, old_row) in new.iter().zip(row_of) {
        if let Some(length) = old_row.and_then(|row| lengths.get_mut(row)) {
            *length = new_row.cells.len();
        }
    }
    for ((row, columns), length) in old.iter().zip(&layout.rows).zip(lengths) {
        let gone = columns.iter().skip(length).flatten();
        for cell in gone.filter_map(|index| row.cells.get(*index)) {
            expressible(&cell.text, &mut kept.lost);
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
    kept: &mut Kept,
) -> Vec<TableRow> {
    let mut merged = old.to_vec();
    for ((row, columns), new) in merged.iter_mut().zip(&layout.rows).zip(new) {
        for (index, new) in columns.iter().zip(&new.cells) {
            if let Some(cell) = index.and_then(|index| row.cells.get_mut(index)) {
                cell.text = merge_lines(&cell.text, &new.text, kept);
            }
        }
    }
    merged
}

/// Which row is which: the same ones, and between those the ones that are most alike.
fn pair_rows(old: &[TableRow], layout: &Layout, new: &[TableRow]) -> Vec<Pair> {
    /// The most combinations that are looked at in one place.
    const MAX_COMBINATIONS: usize = 10_000;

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
        if have.len().saturating_mul(want.len()) > MAX_COMBINATIONS {
            pairs.extend(have.zip(want).map(|(have, want)| Pair { have, want }));
            continue;
        }
        let traits = |rows: &[Vec<Vec<Inline>>]| -> Vec<RowTraits> {
            let of_row = |row: &Vec<Vec<Inline>>| RowTraits::of(row.iter().map(Vec::as_slice));
            rows.iter().map(of_row).collect()
        };
        let (a, b) = (traits(&old[have.clone()]), traits(&new[want.clone()]));
        let value = |x: usize, y: usize| a[x].alike(&b[y]).map(|alike| 1 + alike);
        let found = best_pairs(a.len(), b.len(), value).into_iter();
        pairs.extend(found.map(|pair| Pair {
            have: have.start + pair.have,
            want: want.start + pair.want,
        }));
    }
    pairs
}
