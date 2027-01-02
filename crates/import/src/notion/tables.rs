//! The databases of an export: their columns, and what each row has in them.

use std::collections::{HashMap, HashSet};

use zettel_api::{Database as Limit, OptionName, PropertyName};

use super::cells::{CellValue, ColumnKind, Find, Hint, Raw, is_unticked, kind_of, read};
use crate::vault::folded;

/// How many options a property can have that is made by an import.
const MOST_OPTIONS: usize = 100;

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
        let names = rows.next().unwrap_or_default().into_iter().skip(1);
        let columns = names.map(|name| RawColumn {
            name,
            hint: Hint::Unknown,
        });
        let columns: Vec<_> = columns.collect();
        let rows = rows.map(|row| {
            let mut cells = row.into_iter();
            RawRow {
                title: cells.next().unwrap_or_default(),
                id: None,
                cells: cells.take(columns.len()).map(Raw::of).collect(),
            }
        });
        let rows = rows.collect();
        Self {
            columns,
            rows,
            left_out: 0,
        }
    }

    /// The place of the column with this name, which is added if there is none.
    fn column(&mut self, name: &str, hint: Hint) -> Option<usize> {
        let place = self.columns.iter().position(|column| column.name == name);
        let place = match place {
            Some(place) => place,
            None if self.columns.len() >= MOST_COLUMNS => {
                self.left_out += 1;
                return None;
            }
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
            let column = self.column(&name, hint).filter(|_| !raw.is_empty());
            let Some((column, row)) = column.zip(self.rows.get_mut(row)) else {
                continue;
            };
            if row.cells.len() <= column {
                bytes += (column + 1 - row.cells.len()) * size_of::<Raw>();
                row.cells.resize_with(column + 1, Raw::default);
            }
            if let Some(cell) = row.cells.get_mut(column) {
                bytes += raw.bytes();
                *cell = raw;
            }
        }
        bytes
    }

    /// Adds the columns that only another table of the same database has. `same` says which of its rows each of these is.
    pub(super) fn add(&mut self, mut other: Self, same: &[Option<usize>]) -> usize {
        let mut bytes = 0;
        let known: HashSet<String> = self.columns.iter().map(|it| it.name.clone()).collect();
        let columns = other.columns.iter().enumerate();
        let missing = columns.filter(|(_, column)| !known.contains(&column.name));
        let missing: Vec<(usize, String)> = missing
            .map(|(at, column)| (at, column.name.clone()))
            .collect();
        for (row, theirs) in same.iter().enumerate() {
            let Some(theirs) = theirs.and_then(|theirs| other.rows.get_mut(theirs)) else {
                continue;
            };
            let cells = missing.iter().filter_map(|(at, name)| {
                let raw = std::mem::take(theirs.cells.get_mut(*at)?);
                Some((name.clone(), Hint::Unknown, raw))
            });
            let cells: Vec<_> = cells.collect();
            bytes += self.tell(row, cells);
        }
        bytes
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
}

/// A name that no other column has.
fn unique(name: &str, place: usize, taken: &mut HashSet<String>) -> PropertyName {
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let short: String = name.chars().take(PropertyName::MAX_CHARS - 6).collect();
    let fallback = format!("Column {}", place + 1);
    let base = match PropertyName::try_from(short.clone()) {
        Ok(_) => short,
        Err(_no_name) => fallback,
    };
    let mut number = 1;
    loop {
        let tried = match number {
            1 => base.clone(),
            number => format!("{base} ({number})"),
        };
        if let Ok(tried) = PropertyName::try_from(tried)
            && taken.insert(folded(tried.as_str()))
        {
            return tried;
        }
        number += 1;
    }
}

fn options(cells: &[&Raw], kind: ColumnKind, find: Find<'_>) -> Vec<Choice> {
    let (mut options, mut known) = (Vec::new(), HashSet::new());
    for cell in cells {
        let names = match read(kind, cell, find) {
            Some(CellValue::Select(name)) => vec![name],
            Some(CellValue::MultiSelect(names)) => names,
            _ => Vec::new(),
        };
        for (at, name) in names.into_iter().enumerate() {
            if known.insert(folded(name.as_str())) {
                let color = cell.options.get(at).map(|(_, color)| color.clone());
                options.push(Choice {
                    name,
                    color: color.unwrap_or_default(),
                });
            }
        }
    }
    options
}

impl Table {
    /// What a database has, once it is known where every page is.
    pub(super) fn of(raw: RawTable, find: Find<'_>) -> Self {
        let RawTable {
            columns,
            rows,
            left_out,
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
            Column {
                leads_to,
                name: unique(&column.name, at, &mut taken),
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

/// Only the letters and digits of a title, which are the same in the name of a file, in a table and on a page.
fn plain(title: &str) -> String {
    let letters = title.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Finds the page of each row by its title: the place among `pages`, each once. Of several with one title the one goes first that says
/// more of the same.
pub(super) fn matched(
    rows: &[RawRow],
    pages: &[(String, String)],
    agreeing: impl Fn(usize, usize) -> usize,
) -> Vec<Option<usize>> {
    let mut by_title = ByTitle::of(pages);
    let found = rows.iter().enumerate();
    let found = found.map(|(row, said)| by_title.take(&said.title, |page| agreeing(row, page)));
    found.collect()
}

/// The pages that no row has yet, by their titles.
#[derive(Default)]
struct ByTitle {
    /// The first one is at the end.
    pages: HashMap<String, Vec<usize>>,
    /// A page is there by its title and by the name of its file, and can be taken by one of them.
    taken: HashSet<usize>,
    /// How many were looked at. Very many rows can have one title, and as many pages.
    looked_at: usize,
}

impl ByTitle {
    fn of(pages: &[(String, String)]) -> Self {
        let mut by_title = Self::default();
        for (at, (title, name)) in pages.iter().enumerate().rev() {
            let (title, name) = (plain(title), plain(name));
            // The name of a file can be all that there is, and it is cut.
            if name != title {
                by_title.pages.entry(name).or_default().push(at);
            }
            by_title.pages.entry(title).or_default().push(at);
        }
        by_title
    }

    /// Takes the page with this title that agrees most. Of a thousand a few are compared, and one that is gone is never seen again.
    fn take(&mut self, title: &str, agrees: impl Fn(usize) -> usize) -> Option<usize> {
        let same = self.pages.get_mut(&plain(title))?;
        let mut free = Vec::new();
        while free.len() < MOST_COMPARED
            && let Some(page) = same.pop()
        {
            self.looked_at += 1;
            if !self.taken.contains(&page) {
                free.push(page);
            }
        }
        let best = match free.as_slice() {
            [only] => *only,
            several => several
                .iter()
                .copied()
                .rev()
                .max_by_key(|page| agrees(*page))?,
        };
        same.extend(free.into_iter().rev().filter(|page| *page != best));
        self.taken.insert(best);
        Some(best)
    }
}

const MOST_COMPARED: usize = 50;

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

    #[test]
    fn a_row_finds_its_page_by_its_title() {
        let table = RawTable::of_csv("Name\nTea: green\nTea: green\nGone\n\"A long, long name\"\n");
        let page = |title: &str, name: &str| (title.to_owned(), name.to_owned());
        let pages = [
            page("Tea: green", "Tea green"),
            page("Tea: green", "Tea green"),
            page("A long, long name", "A long long"),
            page("Other", "Other"),
        ];
        let found = matched(&table.rows, &pages, |row, page| {
            usize::from(row + page == 1)
        });
        assert_eq!(found, [Some(1), Some(0), None, Some(2)]);
    }

    /// Counted, and not timed: each row looks at no more pages than it compares, and at each that is taken once.
    #[test]
    fn rows_with_one_title_do_not_look_at_all_pages_again() {
        const MANY: usize = 5_000;
        let pages: Vec<_> = (0..MANY)
            .map(|at| (String::new(), format!("{at}")))
            .collect();
        let mut by_title = ByTitle::of(&pages);
        for row in 0..3 * MANY {
            // The first of those that are there, as all agree alike.
            let expected = (row < MANY).then_some(row);
            assert_eq!(by_title.take("", |_| 0), expected);
        }
        assert!(
            by_title.looked_at <= (MOST_COMPARED + 1) * MANY,
            "{}",
            by_title.looked_at
        );
    }
}
