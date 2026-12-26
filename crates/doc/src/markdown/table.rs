//! Writes tables.

use std::collections::BTreeMap;

use zettel_api::{CellKind, CellSpan, TableCell, TableRow};

use super::spans::{Place, line};
use super::{Loss, Losses, Names};

/// The lines of a table, or `None` when they would have more than `max_bytes`. Without any cell
/// there are none.
///
/// Markdown has one row of headers at the top and nothing merged. The content of a merged cell goes
/// into the first of the cells it covers, so that all others keep their columns.
pub(super) fn table(
    rows: &[TableRow],
    names: &Names,
    lost: &mut Losses,
    max_bytes: usize,
) -> Option<Vec<String>> {
    let is_simple = |(index, row): (usize, &TableRow)| {
        let kind = if index == 0 {
            CellKind::Header
        } else {
            CellKind::Data
        };
        let width = rows.first().map(|first| first.cells.len());
        width == Some(row.cells.len())
            && row.cells.iter().all(|cell| {
                (cell.kind, cell.columns, cell.rows) == (kind, CellSpan::MIN, CellSpan::MIN)
            })
    };
    let mut lines = Vec::new();
    let mut bytes = 0;
    let mut width = 0;
    let mut grid = Grid::default();
    for row in rows {
        let cells = grid.row(&row.cells, |cell| {
            line(&cell.text, Place::Cell, names, lost)
        });
        width = width.max(cells.len());
        bytes += cells.iter().map(|cell| cell.len() + SIDES).sum::<usize>();
        // Every row is filled up to the longest, so that none is cut to the length of the first.
        if bytes > max_bytes || rows.len().saturating_mul(width) > max_bytes / SIDES {
            return None;
        }
        lines.push(cells);
    }
    if width == 0 || !rows.iter().enumerate().all(is_simple) {
        lost.insert(Loss::TableLayout);
    }
    if width == 0 {
        return Some(Vec::new());
    }
    let mut lines: Vec<String> = lines
        .into_iter()
        .map(|mut cells| {
            cells.resize(width, String::new());
            written(&cells)
        })
        .collect();
    lines.insert(1, written(&vec!["---".to_owned(); width]));
    Some(lines)
}

/// The bytes around each cell.
const SIDES: usize = 3;

fn written(cells: &[String]) -> String {
    let mut line = String::from("|");
    for cell in cells {
        line.push(' ');
        line.push_str(cell);
        if !cell.is_empty() {
            line.push(' ');
        }
        line.push('|');
    }
    line
}

/// Finds the column of each cell.
#[derive(Default)]
struct Grid {
    /// For each column under a cell that covers several rows, how many more it covers.
    covered: BTreeMap<usize, u8>,
}

impl Grid {
    /// The cells of the next row, with an empty one for each that is merged into another.
    fn row(
        &mut self,
        cells: &[TableCell],
        mut write: impl FnMut(&TableCell) -> String,
    ) -> Vec<String> {
        let mut covered = std::mem::take(&mut self.covered);
        let mut row = Vec::new();
        let mut skip = |row: &mut Vec<String>, below: &mut BTreeMap<usize, u8>| {
            while let Some(rows) = covered.remove(&row.len()) {
                cover(below, row.len(), rows);
                row.push(String::new());
            }
        };
        for cell in cells {
            skip(&mut row, &mut self.covered);
            let first = row.len();
            row.push(write(cell));
            row.resize(first + usize::from(cell.columns.get()), String::new());
            for column in first..row.len() {
                cover(&mut self.covered, column, cell.rows.get());
            }
        }
        skip(&mut row, &mut self.covered);
        // Those further to the right, with nothing between.
        for (column, rows) in covered {
            if column >= row.len() {
                row.resize(column + 1, String::new());
                cover(&mut self.covered, column, rows);
            }
        }
        row
    }
}

/// Notes a cell of `rows` rows, this one included.
fn cover(below: &mut BTreeMap<usize, u8>, column: usize, rows: u8) {
    if let Some(rows) = rows.checked_sub(1).filter(|rows| *rows > 0) {
        below.insert(column, rows);
    }
}
