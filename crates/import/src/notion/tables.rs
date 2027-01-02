//! The databases of an export: their columns, and what each row has in them.

use std::collections::{HashMap, HashSet};

use unicode_normalization::UnicodeNormalization as _;
use zettel_api::{Database as Limit, OptionName, PropertyName};

use super::cells::{CellValue, ColumnKind, Find, Hint, Raw, is_unticked, kind_of, read};
use super::columns::{MOST_OPTIONS, options, unique};
use super::same::{Found, found};

/// A column before its kind is known.
#[derive(Debug, Clone)]
pub(super) struct RawColumn {
    pub(super) name: String,
    pub(super) hint: Hint,
}

#[derive(Debug, Default)]
pub(super) struct RawRow {
    /// The name of its page.
    pub(super) title: String,
    pub(super) id: Option<String>,
    /// As many as there are columns, or fewer.
    pub(super) cells: Vec<Raw>,
}

#[derive(Debug, Default)]
pub(super) struct RawTable {
    /// Without that of the titles.
    pub(super) columns: Vec<RawColumn>,
    pub(super) rows: Vec<RawRow>,
    /// How many values there was no column for.
    left_out: usize,
    unsure: Vec<Unsure>,
    /// What the column of the titles is called.
    pub(super) titles: String,
    pub(super) damage: TableDamage,
}

/// What is wrong with the file of a table.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum TableDamage {
    #[default]
    None,
    /// A few of its letters could not be read.
    Letters,
    /// Nobody can read it. Its rows that have a page are there, with what these say.
    Lost,
}

/// Rows of which one table has values, and nobody knows which row has which. The page of a row can still say it.
#[derive(Debug)]
struct Unsure {
    rows: Vec<usize>,
    /// The places of the columns, and how many values there were in each.
    columns: Vec<(usize, usize)>,
}

/// More columns than anybody has, so that a file cannot have a column of its own for each row.
const MOST_COLUMNS: usize = 1_000;

impl RawTable {
    /// How much memory the table in a CSV takes, before it is read.
    pub(super) fn weigh_csv(text: &str) -> usize {
        let cells = text.matches([',', '\n']).count() + 1;
        text.len() + cells * (size_of::<Raw>() + 16)
    }

    /// What a CSV says. Its first column has the titles.
    pub(super) fn of_csv(text: &str) -> Self {
        let mut rows = super::csv::rows(text);
        let mut names = rows.next().unwrap_or_default().into_iter();
        let titles = names.next().unwrap_or_default();
        let columns = names.map(|name| RawColumn {
            name,
            hint: Hint::Unknown,
        });
        let columns: Vec<_> = columns.collect();
        let mut table = Self {
            columns,
            titles,
            ..Self::default()
        };
        for row in rows {
            let mut cells = row.into_iter();
            let title = cells.next().unwrap_or_default();
            table.push(title, None, cells.map(Raw::of).collect());
        }
        table
    }

    /// One more row. What is behind the last column is counted, and stays out.
    pub(super) fn push(&mut self, title: String, id: Option<String>, mut cells: Vec<Raw>) {
        let behind = cells.iter().skip(self.columns.len());
        self.left_out += behind.filter(|cell| !cell.is_empty()).count();
        cells.truncate(self.columns.len());
        self.rows.push(RawRow { title, id, cells });
    }

    /// The place of the column with this name, which is added if there is none.
    fn column(&mut self, name: &str, hint: Hint) -> Option<usize> {
        let place = self.columns.iter().position(|column| column.name == name);
        let place = match place {
            Some(place) => place,
            None if self.columns.len() >= MOST_COLUMNS => return None,
            None => {
                self.columns.push(RawColumn {
                    name: name.to_owned(),
                    hint,
                });
                self.columns.len() - 1
            }
        };
        if let Some(column) = self.columns.get_mut(place)
            && column.hint == Hint::Unknown
        {
            column.hint = hint;
        }
        Some(place)
    }

    /// Puts into a row what its page says of itself. That counts more than what a table says, which can be cut. Returns how much
    /// more memory the table takes.
    pub(super) fn tell(
        &mut self,
        row: usize,
        said: impl IntoIterator<Item = (String, Hint, Raw)>,
    ) -> usize {
        let mut bytes = 0;
        for (name, hint, raw) in said {
            if hint == Hint::Title {
                continue;
            }
            let column = self.column(&name, hint);
            bytes += self.put(row, column, raw);
        }
        bytes
    }

    /// Puts a value into a cell, unless it says nothing. Returns how much more memory the table takes.
    fn put(&mut self, row: usize, column: Option<usize>, raw: Raw) -> usize {
        if raw.is_empty() {
            return 0;
        }
        let Some(column) = column else {
            self.left_out += 1;
            return 0;
        };
        let Some(row) = self.rows.get_mut(row) else {
            return 0;
        };
        let mut bytes = raw.bytes();
        if row.cells.len() <= column {
            bytes += (column + 1 - row.cells.len()) * size_of::<Raw>();
            row.cells.resize_with(column + 1, Raw::default);
        }
        if let Some(cell) = row.cells.get_mut(column) {
            *cell = raw;
        }
        bytes
    }

    /// Adds what only another table of the same database has: the rows and the columns that a view hides. Returns how much more
    /// memory the table takes.
    pub(super) fn add(&mut self, mut other: Self) -> usize {
        self.damage = other.damage;
        self.left_out += other.left_out;
        let shared = self.shared_with(&other);
        let (ours, theirs): (Vec<_>, Vec<_>) =
            (self.rows.iter().collect(), other.rows.iter().collect());
        let found = found(&ours, &theirs, &shared);
        let before = self.rows.len();
        let row_of = self.add_rows(&mut other.rows, &found);
        let columns = other.columns.iter();
        let columns: Vec<Option<usize>> = columns
            .map(|column| self.column(&column.name, column.hint))
            .collect();
        let is_shared: HashSet<usize> = shared.into_iter().map(|(_, theirs)| theirs).collect();
        let mut bytes = 0;
        for (part, unsure) in found {
            let is_sure = |at: usize| unsure.binary_search_by_key(&at, |(at, _)| *at).is_err();
            let rows = part.theirs.iter();
            let rows = rows.filter_map(|their| Some((*their, *row_of.get(*their)?)));
            let rows: Vec<(usize, usize)> = rows.collect();
            for (their, our) in &rows {
                let cells = other.rows.get_mut(*their);
                let cells = cells.map(|row| std::mem::take(&mut row.cells));
                let cells = cells.into_iter().flatten().enumerate();
                let is_new = |at: usize| *our >= before || !is_shared.contains(&at);
                for (at, cell) in cells.filter(|(at, _)| is_new(*at) && is_sure(*at)) {
                    bytes += self.put(*our, columns.get(at).copied().flatten(), cell);
                }
            }
            let rows = rows.into_iter().map(|(_, our)| our).collect();
            self.doubt(rows, unsure, &columns);
        }
        bytes
    }

    /// The places of each column that both have.
    fn shared_with(&self, other: &Self) -> Vec<(usize, usize)> {
        let mut places: HashMap<&str, usize> = HashMap::new();
        for (at, column) in self.columns.iter().enumerate() {
            places.entry(&column.name).or_insert(at);
        }
        let theirs = other.columns.iter().enumerate();
        theirs
            .filter_map(|(theirs, column)| Some((*places.get(&*column.name)?, theirs)))
            .collect()
    }

    /// Makes a row of each of theirs that is none yet. Returns which row each of them is.
    fn add_rows(&mut self, theirs: &mut [RawRow], found: &[Found]) -> Vec<usize> {
        let same = found
            .iter()
            .flat_map(|(part, _)| part.theirs.iter().zip(&part.ours));
        let same: HashMap<usize, usize> = same.map(|(their, our)| (*their, *our)).collect();
        let row_of = theirs.iter_mut().enumerate().map(|(their, row)| {
            same.get(&their).copied().unwrap_or_else(|| {
                self.rows.push(RawRow {
                    title: std::mem::take(&mut row.title),
                    ..RawRow::default()
                });
                self.rows.len() - 1
            })
        });
        row_of.collect()
    }

    /// Notes of some rows what nobody knows. `places` are those that the columns have here.
    fn doubt(&mut self, rows: Vec<usize>, unsure: Vec<(usize, usize)>, places: &[Option<usize>]) {
        let mut columns = Vec::new();
        for (at, values) in unsure {
            match places.get(at).copied().flatten() {
                Some(column) => columns.push((column, values)),
                None => self.left_out += values,
            }
        }
        if !columns.is_empty() {
            self.unsure.push(Unsure { rows, columns });
        }
    }

    /// Finds the page of each of these rows by its title, and by what the two say: the place among `pages`. Where nobody can know it,
    /// a row keeps only what its page says as well. Returns how much more memory the table takes, too.
    pub(super) fn find_pages(
        &mut self,
        rows: &[usize],
        pages: &[RawRow],
    ) -> (Vec<Option<usize>>, usize) {
        let theirs: Vec<&RawRow> = rows.iter().filter_map(|row| self.rows.get(*row)).collect();
        let ours: Vec<&RawRow> = pages.iter().collect();
        let shared: Vec<_> = (0..self.columns.len()).map(|at| (at, at)).collect();
        let places: Vec<_> = (0..self.columns.len()).map(Some).collect();
        let (mut page_of, mut bytes) = (vec![None; rows.len()], 0);
        for (part, unsure) in found(&ours, &theirs, &shared) {
            for (page, row) in part.ours.iter().zip(&part.theirs) {
                if let Some(slot) = page_of.get_mut(*row) {
                    *slot = Some(*page);
                }
            }
            let of_part = part.theirs.iter().filter_map(|at| rows.get(*at));
            let of_part: Vec<usize> = of_part.copied().collect();
            for (at, row) in of_part.iter().enumerate() {
                let page = part.ours.get(at).and_then(|page| pages.get(*page));
                bytes += self.only_of_page(*row, page, &unsure);
            }
            self.doubt(of_part, unsure, &places);
        }
        (page_of, bytes)
    }

    /// Leaves in these columns of a row what its page says, and nothing else.
    fn only_of_page(
        &mut self,
        row: usize,
        page: Option<&RawRow>,
        unsure: &[(usize, usize)],
    ) -> usize {
        let mut bytes = 0;
        for (column, _) in unsure {
            let cells = self.rows.get_mut(row).map(|row| &mut row.cells);
            if let Some(cell) = cells.and_then(|cells| cells.get_mut(*column)) {
                *cell = Raw::default();
            }
            if let Some(own) = page.and_then(|page| page.cells.get(*column)) {
                bytes += self.put(row, Some(*column), own.clone());
            }
        }
        bytes
    }

    /// How many values no row has, because nobody knows which one it is: by the places of the columns.
    fn unclear(&self) -> Vec<(usize, usize)> {
        let mut lost: HashMap<usize, usize> = HashMap::new();
        for Unsure { rows, columns } in &self.unsure {
            let mut missing: HashMap<usize, usize> = columns.iter().copied().collect();
            let cells = rows.iter().filter_map(|row| self.rows.get(*row));
            let cells = cells.flat_map(|row| row.cells.iter().enumerate());
            for (at, _) in cells.filter(|(_, cell)| !cell.is_empty()) {
                if let Some(missing) = missing.get_mut(&at) {
                    *missing = missing.saturating_sub(1);
                }
            }
            for (at, missing) in missing {
                *lost.entry(at).or_default() += missing;
            }
        }
        let mut lost: Vec<_> = lost.into_iter().filter(|(_, lost)| *lost > 0).collect();
        lost.sort_unstable();
        lost
    }
}

/// An option, and the name of its colour where it comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub name: OptionName,
    pub color: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: PropertyName,
    /// The name that it had, if that is too long or could not be one.
    pub was_called: Option<String>,
    pub kind: ColumnKind,
    /// Those of a select, in the order in which they come.
    pub options: Vec<Choice>,
    /// The first page that a relation leads to, by its place.
    pub leads_to: Option<usize>,
    /// It was of a kind that cannot be told from the file, or that there is none of here.
    pub was_other: bool,
}

/// A database of the export.
#[derive(Debug)]
pub struct Table {
    /// As many as a database can have.
    pub columns: Vec<Column>,
    /// Whether the file says nothing of the kinds, so that they are those that the cells look like.
    pub is_guessed: bool,
    /// What the columns are called in the file, those that there is no room for as well.
    names: Vec<String>,
    rows: Vec<Vec<Raw>>,
    /// How many values there was no column for.
    pub left_out: usize,
    /// The names of columns, and how many values of each are left out because nobody can tell which row has them: several are called
    /// the same and say the same otherwise.
    pub unclear: Vec<(String, usize)>,
    /// What somebody has called the column of the titles. Here that is always the title of the page.
    pub titles: Option<String>,
    pub damage: TableDamage,
}

impl Table {
    /// What a database has, once it is known where every page is.
    pub(super) fn of(raw: RawTable, find: Find<'_>) -> Self {
        let unclear = raw.unclear().into_iter().filter_map(|(at, values)| {
            let column = raw.columns.get(at)?;
            Some((column.name.clone(), values))
        });
        let unclear = unclear.collect();
        let RawTable {
            columns,
            rows,
            left_out,
            unsure: _,
            titles,
            damage,
        } = raw;
        let is_guessed =
            !columns.is_empty() && columns.iter().all(|column| column.hint == Hint::Unknown);
        let mut taken = HashSet::new();
        let made = columns.iter().enumerate().take(Limit::MAX_COLUMNS);
        let made = made.map(|(at, column)| {
            let cells = rows.iter().filter_map(|row| row.cells.get(at));
            let cells: Vec<&Raw> = cells.filter(|cell| !cell.is_empty()).collect();
            let (mut kind, mut was_other) = kind_of(column.hint, &cells, (rows.len(), find));
            let mut options = options(&cells, kind, find);
            if options.len() > MOST_OPTIONS {
                (kind, was_other) = (ColumnKind::Text, true);
                options.clear();
            }
            let mut pages = cells
                .iter()
                .filter_map(|cell| match read(kind, cell, find) {
                    Some(CellValue::Pages(pages)) => pages.first().copied(),
                    _ => None,
                });
            let leads_to = pages.next().filter(|_| kind == ColumnKind::Relation);
            let name = unique(&column.name, at, &mut taken);
            let whole: Vec<&str> = column.name.split_whitespace().collect();
            let whole: String = whole.join(" ").nfc().collect();
            Column {
                leads_to,
                was_called: (!name.as_str().starts_with(&whole)).then_some(whole),
                name,
                kind,
                options,
                was_other,
            }
        });
        Self {
            columns: made.collect(),
            is_guessed,
            names: columns.into_iter().map(|column| column.name).collect(),
            rows: rows.into_iter().map(|row| row.cells).collect(),
            left_out,
            unclear,
            // Notion calls it so, and nobody has to hear of that.
            titles: Some(titles.trim().to_owned()).filter(|it| !matches!(&**it, "" | "Name")),
            damage,
        }
    }

    /// What a row has, by the columns.
    pub(super) fn row(&self, row: usize, find: Find<'_>) -> RowSays {
        let mut says = RowSays::default();
        let cells = self.rows.get(row).into_iter().flatten().enumerate();
        for (at, cell) in cells.filter(|(_, cell)| !cell.is_empty()) {
            let value = match self.columns.get(at) {
                Some(column) if is_unticked(column.kind, cell) => continue,
                Some(column) => read(column.kind, cell, find),
                None => None,
            };
            match (value, self.names.get(at)) {
                (Some(value), _) => says.values.push((at, value)),
                (None, Some(name)) => says.rest.push((name.clone(), cell.text.trim().to_owned())),
                (None, None) => {}
            }
        }
        says
    }

    /// What the text of a page can say of a row at its top: see [`super::text::without_properties`].
    pub(super) fn said(&self, row: usize) -> HashMap<&str, &str> {
        let cells = self.rows.get(row).into_iter().flatten();
        let pairs = self.names.iter().zip(cells);
        pairs
            .map(|(name, cell)| (name.as_str(), cell.text.as_str()))
            .collect()
    }
}

/// What a row has in its database.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RowSays {
    /// By the places of the columns.
    pub values: Vec<(usize, CellValue)>,
    /// What no cell can hold, such as a text that is too long, each with the name of its column: it goes on the page.
    pub rest: Vec<(String, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nowhere(_: &str) -> Option<usize> {
        None
    }

    #[test]
    fn a_table_has_columns_and_rows() {
        let long = "x".repeat(3_000);
        let text = format!("Name,Done,Note,note,\r\nTea,Yes,{long},a,1\r\nSoup,No,,b,2\r\n");
        let table = Table::of(RawTable::of_csv(&text), &nowhere);
        let names: Vec<_> = table
            .columns
            .iter()
            .map(|it| (it.name.as_str(), it.kind))
            .collect();
        use ColumnKind as K;
        let expected = [
            ("Done", K::Checkbox),
            ("Note", K::Text),
            ("note (2)", K::Text),
            ("Column 4", K::Number),
        ];
        assert_eq!(names, expected);
        assert!(table.is_guessed);
        let tea = table.row(0, &nowhere);
        assert_eq!(tea.rest, [("Note".to_owned(), long)]);
        assert_eq!(tea.values.len(), 3);
        assert_eq!(tea.values[0], (0, CellValue::Ticked));
        assert_eq!(table.row(1, &nowhere).values.len(), 2);
    }

    /// What each row of a table says in its columns.
    fn cells(table: &RawTable) -> Vec<Vec<&str>> {
        let rows = table.rows.iter();
        rows.map(|row| row.cells.iter().map(|cell| &*cell.text).collect())
            .collect()
    }

    #[test]
    fn a_table_gets_what_only_the_other_one_has() {
        // Another order, a row that the first one hides, and two that are the same wherever both say something.
        let mut table = RawTable::of_csv("Name,Amount\nTea,1\nTea,2\nSoup,5\nSoup,5\n");
        let more = "Name,Note,Amount,Kind\nSoup,x,5,k\nTea,b,2,\nTea,c,3,\nTea,a,1,\nSoup,y,5,k\n";
        table.add(RawTable::of_csv(more));
        let expected: [&[&str]; 5] = [
            &["1", "a"],
            &["2", "b"],
            &["5", "", "k"],
            &["5", "", "k"],
            &["3", "c"],
        ];
        assert_eq!(cells(&table), expected);
        assert_eq!(table.unclear(), [(1, 2)]);
        // The page of a row knows what it is.
        let note = |text: &str| ("Note".to_owned(), Hint::Unknown, Raw::of(text.to_owned()));
        table.tell(2, [note("y")]);
        assert_eq!(table.unclear(), [(1, 1)]);
        let table = Table::of(table, &nowhere);
        assert_eq!(table.unclear, [("Note".to_owned(), 1)]);
    }

    #[test]
    fn a_row_finds_its_page_by_its_title() {
        let text =
            "Name,N\nTea: green,1\nTea: green,2\nGone\n\"A long, long name\"\nTwo,a\nTwo,b\n";
        let mut table = RawTable::of_csv(text);
        let page = |title: &str, said: &str| RawRow {
            title: title.to_owned(),
            id: None,
            cells: vec![Raw::of(said.to_owned())],
        };
        let pages = [
            page("Tea: green", "2"),
            page("Tea green", "1"),
            page("A long, long name", ""),
            page("Other", ""),
            page("Two", "c"),
        ];
        let (found, _) = table.find_pages(&[0, 1, 2, 3, 4, 5], &pages);
        assert_eq!(found, [Some(1), Some(0), None, Some(2), Some(4), None]);
        // Nobody knows which of the two it is, so it has what its page says.
        let expected: [&[&str]; 6] = [&["1"], &["2"], &[], &[], &["c"], &[""]];
        assert_eq!(cells(&table), expected);
        assert_eq!(table.unclear(), [(0, 1)]);
    }
}
