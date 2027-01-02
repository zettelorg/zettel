//! Tables. A cell holds one line of text here, and no two cells are merged.

use zettel_api::{
    BlockContent, CellKind, CellSpan, ImportWarning, Inline, Mark, TableCell, TableRow,
};
use zettel_import::{
    Block as Source, CellKind as Kind, ImageBlock, Inline as Piece, Marks, Numbering, Table,
    TableCell as Cell, TaskState, TextBlock, TextKind, TextRun,
};

use super::Page;

/// How many empty cells a page gets at most for those that were merged or missing. Two numbers in the markup
/// can ask for billions.
pub(super) const MOST_FILLERS: usize = 20_000;

/// Between the cells of a table that is in a cell.
const BETWEEN: &str = " | ";

/// The rows as they come out: full of cells, all of the same size.
struct Grid {
    rows: Vec<TableRow>,
    /// For each column, how many of the next rows a cell above covers.
    covered: Vec<usize>,
}

impl Grid {
    fn is_covered(&self, column: usize) -> bool {
        self.covered.get(column).is_some_and(|rows| *rows > 0)
    }

    fn cover(&mut self, column: usize, rows: usize) {
        if self.covered.len() <= column {
            self.covered.resize(column + 1, 0);
        }
        if let Some(covered) = self.covered.get_mut(column) {
            *covered = rows;
        }
    }
}

fn cell(kind: CellKind, text: Vec<Inline>) -> TableCell {
    TableCell {
        kind,
        columns: CellSpan::MIN,
        rows: CellSpan::MIN,
        text,
    }
}

impl Page<'_> {
    pub(super) fn table(&mut self, table: &Table, depth: u8) {
        self.caption_block(&table.caption, depth);
        let mut pictures = Vec::new();
        let mut grid = Grid {
            rows: Vec::new(),
            covered: Vec::new(),
        };
        for (index, row) in table.rows.iter().enumerate() {
            let below = table.rows.len() - index - 1;
            let mut cells = Vec::new();
            for source in &row.cells {
                self.covered_cells(&mut grid, &mut cells);
                self.cell(source, below, &mut grid, &mut cells, &mut pictures);
            }
            self.rest_of_row(&mut grid, &mut cells);
            grid.rows.push(TableRow { cells });
        }
        self.fill_up(&mut grid.rows);
        if grid.rows.iter().any(|row| !row.cells.is_empty()) {
            self.push(BlockContent::Table { rows: grid.rows }, depth);
        }
        for picture in pictures {
            self.image(picture, depth);
        }
    }

    /// Whether there may be so many more empty cells.
    fn takes_fillers(&mut self, count: usize) -> bool {
        let left = self.fillers.checked_sub(count);
        self.fillers = left.unwrap_or(self.fillers);
        self.budget.add_nodes(left.map_or(0, |_| count));
        left.is_some()
    }

    /// Goes past the columns that a cell further up covers.
    fn covered_cells(&mut self, grid: &mut Grid, cells: &mut Vec<TableCell>) {
        while grid.is_covered(cells.len()) {
            let column = cells.len();
            let left = grid.covered.get(column).map_or(0, |rows| rows - 1);
            grid.cover(column, left);
            cells.push(cell(CellKind::Data, Vec::new()));
        }
    }

    /// A row can end before the last column that a cell further up covers.
    fn rest_of_row(&mut self, grid: &mut Grid, cells: &mut Vec<TableCell>) {
        let last = grid.covered.iter().rposition(|rows| *rows > 0);
        let missing = last.map_or(0, |last| (last + 1).saturating_sub(cells.len()));
        let is_filled = self.takes_fillers(missing);
        for column in cells.len()..cells.len() + missing {
            let left = grid
                .covered
                .get(column)
                .map_or(0, |rows| rows.saturating_sub(1));
            grid.cover(column, left);
            if is_filled {
                cells.push(cell(CellKind::Data, Vec::new()));
            }
        }
    }

    /// Puts a cell in the next column, and empty ones where it reached to.
    fn cell<'t>(
        &mut self,
        source: &'t Cell,
        below: usize,
        grid: &mut Grid,
        cells: &mut Vec<TableCell>,
        pictures: &mut Vec<&'t ImageBlock>,
    ) {
        let kind = match source.kind {
            Kind::Header => CellKind::Header,
            Kind::Data => CellKind::Data,
        };
        let mut text = Vec::new();
        self.cell_text(&source.blocks, &mut text, pictures);
        self.budget.add_nodes(1);
        let column = cells.len();
        cells.push(cell(kind, text));
        let (columns, rows) = (usize::from(source.columns), usize::from(source.rows));
        if columns.max(rows) <= 1 {
            return;
        }
        self.tally.once(ImportWarning::MergedCells);
        let (columns, rows) = (columns.max(1), rows.clamp(1, below + 1));
        if !self.takes_fillers(columns.saturating_mul(rows) - 1) {
            return;
        }
        for covered in column..column + columns {
            // Another cell may reach down to here: the table was not sound.
            let from_above = grid.covered.get(covered).copied().unwrap_or(0);
            grid.cover(covered, (rows - 1).max(from_above.saturating_sub(1)));
            if covered > column {
                cells.push(cell(kind, Vec::new()));
            }
        }
    }

    /// Makes all rows as long as the longest.
    fn fill_up(&mut self, rows: &mut [TableRow]) {
        let longest = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
        let missing = rows.iter().map(|row| longest - row.cells.len()).sum();
        if !self.takes_fillers(missing) {
            return;
        }
        for row in rows {
            row.cells
                .resize_with(longest, || cell(CellKind::Data, Vec::new()));
        }
    }

    /// Everything in a cell as one text, with line breaks. Its pictures cannot be in there.
    fn cell_text<'t>(
        &mut self,
        blocks: &'t [Source],
        text: &mut Vec<Inline>,
        pictures: &mut Vec<&'t ImageBlock>,
    ) {
        let mut number = 0;
        for block in blocks {
            if let Source::Image(image) = block {
                self.tally.once(ImportWarning::CellFlattened);
                pictures.push(image);
                continue;
            }
            if !text.is_empty() {
                self.line_break(text);
            }
            match block {
                Source::Text(block) => {
                    number = self.prefix(block, number, text);
                    text.extend(self.line(&block.line));
                    self.cell_text(&block.children, text, pictures);
                }
                Source::Code(code) => {
                    self.tally.once(ImportWarning::CellFlattened);
                    self.text(&code.text, vec![Mark::Code], text);
                }
                Source::Divider => {
                    self.tally.once(ImportWarning::CellFlattened);
                    self.text("———", Vec::new(), text);
                }
                Source::Table(table) => self.table_text(table, text, pictures),
                Source::File(file) => {
                    self.tally.once(ImportWarning::CellFlattened);
                    let link = zettel_import::LinkTarget::File(file.clone());
                    text.extend(self.line(&[Piece::Text(TextRun {
                        text: file.name.clone(),
                        marks: Marks::default(),
                        link: Some(link.into()),
                    })]));
                }
                // No cell can show rows, so it is a link to them.
                Source::Database { note, title } => {
                    self.tally.once(ImportWarning::CellFlattened);
                    let link = zettel_import::LinkTarget::Note {
                        note: note.clone(),
                        text: zettel_import::NoteLinkText::Title,
                    };
                    text.extend(self.line(&[Piece::Text(TextRun {
                        text: title.clone(),
                        marks: Marks::default(),
                        link: Some(link.into()),
                    })]));
                }
                Source::Image(_) => {}
            }
        }
    }

    /// What stands in front of a line to say what it is. Returns its number, if it is an item of a list that
    /// has them.
    fn prefix(&mut self, block: &TextBlock, before: i64, text: &mut Vec<Inline>) -> i64 {
        let mut number = 0;
        let prefix = match &block.kind {
            TextKind::Paragraph if block.children.is_empty() => return number,
            TextKind::Paragraph
            | TextKind::Heading(_)
            | TextKind::Toggle
            | TextKind::Quote
            | TextKind::Callout(_)
            | TextKind::Notice { .. } => String::new(),
            TextKind::Bulleted => "• ".to_owned(),
            TextKind::Numbered(numbering) => {
                number = match numbering {
                    Numbering::StartAt(start) => i64::from(*start),
                    Numbering::Continue => before + 1,
                };
                format!("{number}. ")
            }
            TextKind::ToDo(TaskState::Done) => "☑ ".to_owned(),
            TextKind::ToDo(TaskState::Open | TaskState::Custom(_)) => "☐ ".to_owned(),
        };
        self.tally.once(ImportWarning::CellFlattened);
        self.text(&prefix, Vec::new(), text);
        number
    }

    /// A table in a cell: a line for each row.
    fn table_text<'t>(
        &mut self,
        table: &'t Table,
        text: &mut Vec<Inline>,
        pictures: &mut Vec<&'t ImageBlock>,
    ) {
        self.tally.once(ImportWarning::CellFlattened);
        text.extend(self.caption(&table.caption));
        let mut is_first = table.caption.is_empty();
        for row in &table.rows {
            if !is_first {
                self.line_break(text);
            }
            is_first = false;
            for (index, cell) in row.cells.iter().enumerate() {
                if index > 0 {
                    self.text(BETWEEN, Vec::new(), text);
                }
                let mut inner = Vec::new();
                self.cell_text(&cell.blocks, &mut inner, pictures);
                text.extend(inner);
            }
        }
    }
}
