//! Writes tables.

use std::collections::BTreeMap;

use zettel_api::{CellKind, CellSpan, MarkdownLoss, TableCell, TableRow};

use super::Losses;
use super::names::Book;
use super::spans::{Place, line};

/// The most cells on a page that are only there to fill the place of a merged or missing one. A few
/// kilobytes of merged cells and empty rows can ask for millions.
pub(super) const MAX_FILLERS: usize = 100_000;

/// The lines of a table, or `None` when it needs more than `fillers`, which are used up.
///
/// Markdown has one row of headers at the top and nothing merged. The content of a merged cell goes
/// into the first of the cells it covers, so that all others keep their columns.
pub(super) fn table(
    rows: &[TableRow],
    book: Book<'_>,
    lost: &mut Losses,
    fillers: &mut usize,
) -> Option<Vec<String>> {
    let layout = Layout::of(rows, *fillers)?;
    let cells = layout.rows.iter().flatten();
    *fillers -= cells.filter(|cell| cell.is_none()).count();
    if !layout.is_plain || !has_header_row(rows) {
        lost.insert(MarkdownLoss::TableLayout);
    }
    let mut lines = Vec::with_capacity(layout.rows.len() + 1);
    for (row, columns) in rows.iter().zip(&layout.rows) {
        let mut cell = |index: Option<usize>| {
            let cell = index.and_then(|index| row.cells.get(index));
            cell.map(|cell| line(&cell.text, Place::Cell, book, lost))
        };
        let cells = columns.iter().map(|index| cell(*index).unwrap_or_default());
        lines.push(written(cells));
    }
    let empty = std::iter::repeat_n(String::new(), layout.width);
    if lines.is_empty() {
        lines.push(written(empty));
    }
    let rule = std::iter::repeat_n("---".to_owned(), layout.width);
    lines.insert(1, written(rule));
    Some(lines)
}

fn written(cells: impl Iterator<Item = String>) -> String {
    let mut line = String::from("|");
    for cell in cells {
        line.push(' ');
        line.push_str(&cell);
        if !cell.is_empty() {
            line.push(' ');
        }
        line.push('|');
    }
    line
}

/// Whether exactly the cells of the first row are headers, as in Markdown.
pub(super) fn has_header_row(rows: &[TableRow]) -> bool {
    rows.iter().enumerate().all(|(index, row)| {
        let kind = match index {
            0 => CellKind::Header,
            _ => CellKind::Data,
        };
        row.cells.iter().all(|cell| cell.kind == kind)
    })
}

/// Where the cells of a table are.
pub(super) struct Layout {
    /// At least one, since Markdown has no table without columns.
    pub(super) width: usize,
    /// For each row and column, the index of the cell in that row. There is none where a cell from the
    /// left or from above goes on, and where the row has ended.
    pub(super) rows: Vec<Vec<Option<usize>>>,
    /// Whether no cell is merged and all rows are equally long.
    pub(super) is_plain: bool,
}

impl Layout {
    /// `None` if more than `max_fillers` places have no cell of their own.
    pub(super) fn of(rows: &[TableRow], max_fillers: usize) -> Option<Self> {
        let mut grid = Grid::default();
        let mut width = 1;
        let mut placed = Vec::with_capacity(rows.len());
        let cells: usize = rows.iter().map(|row| row.cells.len()).sum();
        for row in rows {
            let row = grid.row(&row.cells, max_fillers)?;
            width = width.max(row.len());
            // Every row is filled up to the longest, so that none is cut to the length of the first.
            let places = rows.len().saturating_mul(width);
            if places.saturating_sub(cells) > max_fillers {
                return None;
            }
            placed.push(row);
        }
        let is_whole = |row: &TableRow| {
            let is_single =
                |cell: &TableCell| (cell.columns, cell.rows) == (CellSpan::MIN, CellSpan::MIN);
            row.cells.len() == width && row.cells.iter().all(is_single)
        };
        let is_plain = !rows.is_empty() && rows.iter().all(is_whole);
        for row in &mut placed {
            row.resize(width, None);
        }
        Some(Self {
            width,
            rows: placed,
            is_plain,
        })
    }
}

/// Finds the column of each cell.
#[derive(Default)]
struct Grid {
    /// For each column under a cell that covers several rows, how many more it covers.
    covered: BTreeMap<usize, u8>,
}

impl Grid {
    fn row(&mut self, cells: &[TableCell], max_fillers: usize) -> Option<Vec<Option<usize>>> {
        let mut covered = std::mem::take(&mut self.covered);
        let mut row = Vec::new();
        let mut skip = |row: &mut Vec<Option<usize>>, below: &mut BTreeMap<usize, u8>| {
            while let Some(rows) = covered.remove(&row.len()) {
                cover(below, row.len(), rows);
                row.push(None);
            }
        };
        for (index, cell) in cells.iter().enumerate() {
            skip(&mut row, &mut self.covered);
            let first = row.len();
            row.push(Some(index));
            row.resize(first + usize::from(cell.columns.get()), None);
            for column in first..row.len() {
                cover(&mut self.covered, column, cell.rows.get());
            }
            if row.len() - index - 1 > max_fillers {
                return None;
            }
        }
        skip(&mut row, &mut self.covered);
        // Those further to the right, with nothing between.
        for (column, rows) in covered {
            if column >= row.len() {
                row.resize(column + 1, None);
                cover(&mut self.covered, column, rows);
            }
        }
        Some(row)
    }
}

/// Notes a cell of `rows` rows, this one included.
fn cover(below: &mut BTreeMap<usize, u8>, column: usize, rows: u8) {
    if let Some(rows) = rows.checked_sub(1).filter(|rows| *rows > 0) {
        below.insert(column, rows);
    }
}
