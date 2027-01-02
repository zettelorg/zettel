//! Reading what all pages of an export say of themselves, and putting the rows of each database to their pages.

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek};

use sha2::{Digest as _, Sha256};

use super::NotionExport;
use super::cells::{Hint, Raw};
use super::plan::{Draft, Format, Plan};
use super::same::plain;
use super::tables::{RawColumn, RawRow, RawTable, TableDamage};
use super::text::{at_top, plain_title, without_title};
use crate::archive::{Archive, EntryPath};
use crate::error::ImportError;
use crate::html::{HeadTable, NoHead, PageHead, page_head};
use crate::limits::Limits;
use crate::text::cut;
use crate::tree::{MetaError, NoteId};
use crate::vault::{Asked, Held, decoded, is_hidden};
use crate::zettel::{Lack, lack_of};

/// How much of the top of a row is kept until its row in the table is known.
const TOP: usize = 2_000;

/// How much memory a text takes while it is read, for each of its bytes.
const READING: usize = 4;

/// What a page says of itself.
#[derive(Debug, Default)]
pub(super) struct Said {
    pub(super) title: Option<String>,
    pub(super) head: PageHead,
    /// What may be its properties, in Markdown.
    top: String,
}

impl Said {
    /// What the page of a row says of its properties, by the places of the columns.
    fn cells(&self, columns: &HashMap<&str, usize>) -> Vec<Raw> {
        let of_head = self.head.properties.iter();
        let of_head = of_head.filter_map(|(name, _, raw)| Some((*columns.get(&**name)?, raw)));
        let of_head = of_head.map(|(at, raw)| (at, raw.clone()));
        let of_top = at_top(&self.top, columns).into_iter();
        let of_top = of_top.map(|(at, text)| (at, Raw::of(text)));
        let mut cells = Vec::new();
        for (at, raw) in of_head.chain(of_top) {
            if cells.len() <= at {
                cells.resize_with(at + 1, Raw::default);
            }
            if let Some(cell) = cells.get_mut(at).filter(|cell| cell.is_empty()) {
                *cell = raw;
            }
        }
        cells
    }
}

/// The text of a file, and whether some of it is damaged. `None` if it cannot be read.
pub(super) fn text<R: Read + Seek>(
    archive: &mut Archive<R>,
    entry: &EntryPath,
    room: usize,
) -> Result<Option<(String, bool)>, ImportError> {
    let size = archive.size_of(entry).unwrap_or_default();
    let needs = usize::try_from(size)
        .unwrap_or(usize::MAX)
        .saturating_mul(READING);
    if needs > room {
        return Err(ImportError::NoRoom { needs });
    }
    match archive.read(entry, u64::MAX) {
        Ok(bytes) => Ok(Some(decoded(bytes))),
        Err(error) => match lack_of(error)? {
            Lack::Gone | Lack::Damaged | Lack::UnknownPacking | Lack::TooLarge => Ok(None),
        },
    }
}

/// How long the folder is that Notion puts around all pages, with its stroke: `Export-` and the id of the export. Any other with an
/// id is that of a page.
fn root_of(paths: &[EntryPath]) -> usize {
    let first = paths.first().and_then(|path| path.as_str().split_once('/'));
    let is_around =
        |folder: &str| folder.starts_with("Export-") || super::names::named(folder).1.is_none();
    let Some((folder, _)) = first.filter(|(folder, _)| is_around(folder)) else {
        return 0;
    };
    let is_in = |path: &EntryPath| {
        let rest = path.as_str().strip_prefix(folder);
        rest.is_some_and(|rest| rest.starts_with('/'))
    };
    if paths.iter().all(is_in) {
        folder.len() + 1
    } else {
        0
    }
}

/// An id that is made of something else: as long as one of Notion, and always the same.
pub(super) fn made_of(what: &str) -> String {
    let digest = Sha256::digest(what);
    digest
        .iter()
        .take(16)
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub(super) fn note_id(id: &str) -> Result<NoteId, MetaError> {
    NoteId::parse(id).or(Err(MetaError::NotAnExport))
}

pub(super) struct Reading<R> {
    pub(super) archive: Archive<R>,
    pub(super) paths: Vec<EntryPath>,
    pub(super) root: usize,
    pub(super) plan: Plan,
    pub(super) said: Vec<Said>,
    /// The pages directly below each.
    pub(super) below: HashMap<usize, Vec<usize>>,
    pub(super) held: Held,
    pub(super) most_of_page: u64,
}

pub(super) fn read<R: Read + Seek>(
    archive: Archive<R>,
    limits: &Limits,
    asked: Asked<'_>,
) -> Result<NotionExport<R>, ImportError> {
    let most = limits.max_held_bytes.saturating_sub(archive.held_bytes());
    let mut held = Held::within(most);
    let paths = archive.paths().filter(|path| !is_hidden(path.as_str()));
    let paths: Vec<EntryPath> = paths.cloned().collect();
    let hidden = archive.paths().count() - paths.len();
    let root = root_of(&paths);
    held.add(paths.iter().map(|path| 128 + 2 * path.as_str().len()).sum())?;
    let mut inner: Vec<(usize, String)> = (paths.iter().enumerate())
        .map(|(at, path)| (at, path.as_str().get(root..).unwrap_or_default().to_owned()))
        .collect();
    inner.sort_by_cached_key(|(at, _)| paths.get(*at).and_then(|path| archive.place_of(path)));
    let plan = Plan::of(&inner, &mut held)?;
    drop(inner);
    let mut below: HashMap<usize, Vec<usize>> = HashMap::new();
    for (place, draft) in plan.drafts.iter().enumerate() {
        if let Some(parent) = draft.parent {
            below.entry(parent).or_default().push(place);
        }
    }
    let mut reading = Reading {
        archive,
        paths,
        root,
        plan,
        said: Vec::new(),
        below,
        held,
        most_of_page: limits.max_body_bytes,
    };
    for place in 0..reading.plan.drafts.len() {
        asked.go_on()?;
        let said = reading.said(place)?;
        reading.said.push(said);
    }
    let mut tables = Vec::new();
    for place in 0..reading.plan.drafts.len() {
        asked.go_on()?;
        if let Some(table) = reading.table(place)? {
            tables.push((place, table));
        }
    }
    asked.go_on()?;
    reading.finish(tables, (limits.max_title_chars, hidden))
}

impl<R: Read + Seek> Reading<R> {
    /// What a page says of itself: nothing if nobody can read it. Its page says so later.
    fn said(&mut self, place: usize) -> Result<Said, ImportError> {
        let text = self.plan.drafts.get(place).and_then(|draft| draft.text);
        let Some((entry, format)) =
            text.and_then(|(at, format)| Some((self.paths.get(at)?.clone(), format)))
        else {
            return Ok(Said::default());
        };
        if self.archive.size_of(&entry) > Some(self.most_of_page) {
            return Ok(Said::default());
        }
        let room = self.held.left();
        let text = match text_of(&mut self.archive, &entry, room)? {
            Some((text, _is_damaged)) => text,
            None => return Ok(Said::default()),
        };
        let said = match format {
            Format::Html => match page_head(&text, room) {
                Ok(mut head) => Said {
                    title: Some(std::mem::take(&mut head.title)),
                    head,
                    top: String::new(),
                },
                Err(NoHead::TooComplex) => Said::default(),
                Err(NoHead::NoRoom) => return Err(MetaError::TooManyDetails.into()),
            },
            Format::Markdown => {
                let (title, body) = without_title(&text);
                let body = body.trim_start();
                let top = body.split("\n\n").next().unwrap_or_default();
                Said {
                    title: title.map(plain_title),
                    head: PageHead::default(),
                    top: cut(top, TOP).unwrap_or(top).to_owned(),
                }
            }
        };
        let mut bytes =
            size_of::<Said>() + said.top.len() + said.title.as_ref().map_or(0, String::len);
        for (name, class, raw) in &said.head.properties {
            bytes += name.len() + class.len() + 96 + raw.bytes();
        }
        for (_, cells) in said.head.table.iter().flat_map(|table| &table.rows) {
            bytes += 96 + cells.iter().map(Raw::bytes).sum::<usize>();
        }
        self.held.add(bytes)?;
        Ok(said)
    }

    /// The table of a database, whose rows know their pages from then on. `None` if the page is none.
    fn table(&mut self, place: usize) -> Result<Option<RawTable>, ImportError> {
        let head = self
            .said
            .get_mut(place)
            .and_then(|said| said.head.table.take());
        let of_csv = self.csv(place)?;
        let mut table = match (head, of_csv) {
            (None, None) => return Ok(None),
            (None, Some(table)) => table,
            (Some(head), None) => of_head(head),
            (Some(head), Some(more)) => {
                let mut table = of_head(head);
                let bytes = table.add(more);
                self.held.add(bytes)?;
                table
            }
        };
        let pages = self.below.remove(&place).unwrap_or_default();
        self.put_rows(place, &mut table, pages)?;
        Ok(Some(table))
    }

    fn csv(&mut self, place: usize) -> Result<Option<RawTable>, ImportError> {
        let draft = self.plan.drafts.get(place);
        let entry = draft.and_then(|draft| draft.tables.first());
        let Some(entry) = entry.and_then(|at| self.paths.get(*at)).cloned() else {
            return Ok(None);
        };
        let room = self.held.left();
        // One that nobody can read has no columns, and its rows are there as pages.
        let (text, damage) = match text_of(&mut self.archive, &entry, room)? {
            Some((text, false)) => (text, TableDamage::None),
            Some((text, true)) => (text, TableDamage::Letters),
            None => (String::new(), TableDamage::Lost),
        };
        self.held.add(RawTable::weigh_csv(&text))?;
        let mut table = RawTable::of_csv(&text);
        table.damage = damage;
        Ok(Some(table))
    }

    /// Finds the page of each row of a table, and the row of each page. What has none of the other gets one.
    fn put_rows(
        &mut self,
        database: usize,
        table: &mut RawTable,
        pages: Vec<usize>,
    ) -> Result<(), ImportError> {
        let ids: HashMap<&str, usize> = (pages.iter())
            .filter_map(|page| Some((self.plan.drafts.get(*page)?.id.as_deref()?, *page)))
            .collect();
        let by_id = |row: &RawRow| ids.get(row.id.as_deref()?).copied();
        let mut of_row: Vec<Option<usize>> = table.rows.iter().map(by_id).collect();
        let taken: HashSet<usize> = of_row.iter().flatten().copied().collect();
        let free: Vec<usize> = pages
            .iter()
            .copied()
            .filter(|it| !taken.contains(it))
            .collect();
        let without: Vec<usize> = (0..of_row.len())
            .filter(|row| of_row.get(*row) == Some(&None))
            .collect();
        let pages_say = self.pages_say(table, &without, &free);
        let (found, bytes) = table.find_pages(&without, &pages_say);
        self.held.add(bytes)?;
        for (row, page) in without.iter().zip(found) {
            if let Some(slot) = of_row.get_mut(*row) {
                *slot = page.and_then(|page| free.get(page)).copied();
            }
        }
        let known: HashSet<usize> = of_row.iter().flatten().copied().collect();
        for page in pages.into_iter().filter(|page| !known.contains(page)) {
            table.rows.push(RawRow::default());
            of_row.push(Some(page));
        }
        self.settle(database, table, &of_row)
    }

    /// What these pages are called, and if that is not enough to know the row of one, what each says in the columns of the table.
    fn pages_say(&self, table: &RawTable, rows: &[usize], pages: &[usize]) -> Vec<RawRow> {
        let rows = rows.iter().filter_map(|row| table.rows.get(*row));
        let mut titles: HashMap<String, usize> = HashMap::new();
        for row in rows {
            *titles.entry(plain(&row.title)).or_default() += 1;
        }
        let called = pages.iter().map(|page| {
            let name = self.plan.drafts.get(*page).map(|draft| &*draft.name);
            let name = name.unwrap_or_default();
            let title = self.said.get(*page).and_then(|said| said.title.as_deref());
            let title = title.unwrap_or(name);
            // The name of a file can be all that there is, and it is cut.
            let is_known = titles.contains_key(&plain(title));
            if is_known { title } else { name }.to_owned()
        });
        let called: Vec<String> = called.collect();
        let mut of_pages: HashMap<String, usize> = HashMap::new();
        for title in &called {
            *of_pages.entry(plain(title)).or_default() += 1;
        }
        let columns = table.columns.iter().enumerate();
        let columns: HashMap<&str, usize> =
            columns.map(|(at, column)| (&*column.name, at)).collect();
        let says = pages.iter().zip(called).map(|(page, title)| {
            let known = plain(&title);
            let is_row = titles.contains_key(&known);
            let is_one = titles.get(&known) == Some(&1) && of_pages.get(&known) == Some(&1);
            let said = self.said.get(*page).filter(|_| is_row && !is_one);
            RawRow {
                cells: said.map_or_else(Vec::new, |said| said.cells(&columns)),
                title,
                id: None,
            }
        });
        says.collect()
    }

    fn settle(
        &mut self,
        database: usize,
        table: &mut RawTable,
        of_row: &[Option<usize>],
    ) -> Result<(), ImportError> {
        let stem = self.plan.drafts.get(database);
        let known_by = stem.map(|draft| draft.id.clone().unwrap_or_else(|| draft.stem.clone()));
        let known_by = known_by.unwrap_or_default();
        let mut same: HashMap<String, usize> = HashMap::new();
        for (row, page) in of_row.iter().enumerate() {
            if let Some(page) = page {
                if let Some(draft) = self.plan.drafts.get_mut(*page) {
                    draft.row = Some(row);
                }
                let said = self.said.get_mut(*page);
                let said = said
                    .map(|said| said.head.properties.clone())
                    .unwrap_or_default();
                let said = said
                    .into_iter()
                    .map(|(name, class, raw)| (name, Hint::of(&class), raw));
                self.held.add(table.tell(row, said))?;
                continue;
            }
            // Nothing is on the page of such a row, so the export has no file for it.
            let title = table.rows.get(row).map(|row| row.title.trim().to_owned());
            let title = title.unwrap_or_default();
            let nth = same.entry(title.clone()).or_default();
            *nth += 1;
            self.held.add(crate::tree::PER_NOTE + 4 * title.len())?;
            self.plan.drafts.push(Draft {
                id: Some(made_of(&format!("{known_by}\n{title}\n{nth}"))),
                name: title,
                parent: Some(database),
                row: Some(row),
                ..Draft::default()
            });
        }
        Ok(())
    }
}

fn text_of<R: Read + Seek>(
    archive: &mut Archive<R>,
    entry: &EntryPath,
    room: usize,
) -> Result<Option<(String, bool)>, ImportError> {
    match text(archive, entry, room) {
        Ok(text) => Ok(text),
        Err(ImportError::NoRoom { .. }) => Err(MetaError::TooManyDetails.into()),
        Err(error) => Err(error),
    }
}

/// The table that a page of HTML has. The titles of its rows are in the column that says so, or in the first.
fn of_head(head: HeadTable) -> RawTable {
    let hints: Vec<Hint> = head
        .columns
        .iter()
        .map(|(_, class)| Hint::of(class))
        .collect();
    let title = hints
        .iter()
        .position(|hint| *hint == Hint::Title)
        .unwrap_or(0);
    let titles = head.columns.get(title).map(|(name, _)| name.clone());
    let mut table = RawTable::default();
    table.titles = titles.unwrap_or_default();
    let columns = head.columns.into_iter().zip(hints).enumerate();
    let columns = columns.filter(|(at, _)| *at != title);
    table.columns = columns
        .map(|(_, ((name, _), hint))| RawColumn { name, hint })
        .collect();
    for (id, mut cells) in head.rows {
        let name = match title < cells.len() {
            true => cells.remove(title).text,
            false => String::new(),
        };
        table.push(name, id, cells);
    }
    table
}
