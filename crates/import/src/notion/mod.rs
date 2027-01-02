//! An export of Notion, in both of its forms: as HTML, or as Markdown with a CSV for each database.
//!
//! Every page is a file whose name ends with the id of the page, and what is below it is in the folder of the same name. A database has
//! a table, and each of its rows is a page, if anything is on it. **Notion says what a page is known by**, so importing twice finds
//! what is there, also if somebody has moved it there or given it another name.
//!
//! The reader makes of it the same tree that an export of Trilium has ([`NoteTree`]), so its HTML goes through the same conversion, in
//! the words of [`crate::html`]. What the two forms say of their properties is in [`tables`].

mod cells;
mod columns;
mod csv;
mod days;
mod finish;
mod names;
mod plan;
mod read;
mod same;
mod tables;
mod text;

use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, Write};
use std::sync::Arc;

use time::OffsetDateTime;

use crate::archive::{Archive, ArchiveError, EntryPath, IgnoredEntry};
use crate::convert::{ConvertedNote, size_there};
use crate::document::FileRef;
use crate::error::ImportError;
use crate::html::{self, Pages, ShownDatabase, ShownRows};
use crate::limits::Limits;
use crate::links::{Address, Links};
use crate::tree::{BodyFormat, Note, NoteId, NoteTree};
use crate::vault::{Asked, is_hidden};
use crate::warning::{CountedWarning, Warning};

pub(crate) use self::cells::Raw;
pub use self::cells::{CellValue, ColumnKind};
pub(crate) use self::names::{id as id_of, in_address, is_export};
pub use self::tables::{Choice, Column, RowSays, Table, TableDamage};

/// What a page is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotionKind {
    Page,
    /// Its table is at this place among [`NotionExport::tables`].
    Database(usize),
    /// A row of the table at this place, and which one.
    Row(usize, usize),
    /// A folder that no page belongs to, such as that of a team.
    Folder,
    /// The files that are in no folder with a page.
    Files,
}

/// What a page is beside its [`Note`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotionSheet {
    pub kind: NotionKind,
    /// A sign, if it has one. Pictures are none.
    pub icon: Option<String>,
    /// When it was made and edited last, if it has properties that say it.
    pub times: Option<(OffsetDateTime, OffsetDateTime)>,
    /// It is beside the page that it would be below.
    pub is_too_deep: bool,
    /// Its head takes more work than it may: its title is that of its file, and what else it says stays on the page.
    pub is_unread: bool,
    /// Its whole title, if that is too long for one.
    pub long_title: Option<String>,
    /// Where the links in its title lead on the web. A title here has none.
    pub title_links: Vec<String>,
    /// The properties of a page that is in no database of the export, as somebody gets it who exports one row: each with its name.
    pub says: Vec<(String, String)>,
}

/// What is on a page.
#[derive(Debug)]
pub enum NotionText {
    Html(Box<ConvertedNote>),
    Markdown {
        text: String,
        /// A few of its letters could not be read.
        is_damaged: bool,
    },
    /// It has none.
    Nothing,
    /// It has one that cannot be read.
    Damaged,
    /// It is longer than any page.
    TooLong,
}

/// What an address in a text leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotionLead {
    /// By its place.
    Page(usize),
    File(Arc<FileRef>),
    Nowhere,
}

/// An export of Notion that was vetted, with what it says of its pages.
#[derive(Debug)]
pub struct NotionExport<R> {
    archive: Archive<R>,
    tree: NoteTree,
    /// For each note of the tree.
    sheets: Vec<NotionSheet>,
    tables: Vec<Table>,
    /// The databases, by the page that each is below and its title. `None` if several are called so.
    by_title: HashMap<(usize, String), Option<usize>>,
    most_of_page: u64,
    hidden: usize,
}

impl<R: Read + Seek> NotionExport<R> {
    /// Reads what the pages of an archive that was vetted say of themselves.
    ///
    /// # Errors
    ///
    /// [`ImportError::Meta`] if there is more of it than the limits allow, and [`ImportError::Archive`] if the archive can no
    /// longer be read, or nobody waits for this any more.
    pub fn of(archive: Archive<R>, limits: &Limits, asked: Asked<'_>) -> Result<Self, ImportError> {
        read::read(archive, limits, asked)
    }

    /// What is on a page, within so much memory.
    ///
    /// # Errors
    ///
    /// [`ImportError::NoRoom`], or [`ImportError::Archive`] if the archive can no longer be read.
    pub fn text(&mut self, place: usize, room: usize) -> Result<NotionText, ImportError> {
        let Some(note) = self.tree.notes().get(place) else {
            return Ok(NotionText::Nothing);
        };
        let Some(entry) = note.data_file.clone() else {
            return Ok(NotionText::Nothing);
        };
        if self.archive.size_of(&entry) > Some(self.most_of_page) {
            return Ok(NotionText::TooLong);
        }
        let Some((whole, is_damaged)) = read::text(&mut self.archive, &entry, room)? else {
            return Ok(NotionText::Damaged);
        };
        let Some(note) = self.tree.notes().get(place) else {
            return Ok(NotionText::Nothing);
        };
        if note.format == BodyFormat::Html {
            let needs = room.saturating_mul(2);
            let converted = self.html((place, note), &whole, room.saturating_sub(2 * whole.len()));
            let mut converted = converted.ok_or(ImportError::NoRoom { needs })?;
            if is_damaged {
                let damaged = CountedWarning::once(Warning::InvalidUtf8);
                converted.warnings.push(damaged);
            }
            return Ok(NotionText::Html(Box::new(converted)));
        }
        let (_title, body) = text::without_title(&whole);
        let body = match self.sheets.get(place).map(|sheet| sheet.kind) {
            Some(NotionKind::Row(table, row)) => {
                let said = self.tables.get(table).map(|table| table.said(row));
                text::without_properties(body, &said.unwrap_or_default())
            }
            _ => body.into(),
        };
        Ok(NotionText::Markdown {
            text: text::with_callouts(&body).into_owned(),
            is_damaged,
        })
    }

    /// Streams a file into `out` and returns its size.
    ///
    /// # Errors
    /// See [`Archive::copy_to`]. On an error, what was already written must be discarded.
    pub fn copy_file(
        &mut self,
        entry: &EntryPath,
        out: &mut impl Write,
    ) -> Result<u64, ArchiveError> {
        self.archive.copy_to(entry, out)
    }
}

impl<R> NotionExport<R> {
    fn html(
        &self,
        (place, note): (usize, &Note),
        html: &str,
        room: usize,
    ) -> Option<ConvertedNote> {
        let pages = Beside {
            export: self,
            place,
        };
        self.with_links(note, |links| {
            html::convert_notion(html, note, (links, &pages), room)
        })
    }

    fn with_links<T>(&self, note: &Note, take: impl FnOnce(&Links<'_>) -> T) -> T {
        let size_of = |path: &EntryPath| size_there(&self.archive, path);
        let elsewhere = HashSet::new();
        take(&Links::new(
            &self.tree,
            note,
            &size_of,
            &|_| true,
            &elsewhere,
        ))
    }

    /// The place of a page by its id.
    fn place(&self, id: &str) -> Option<usize> {
        self.tree.place(&NoteId::parse(id).ok()?)
    }

    fn kind(&self, place: usize) -> Option<NotionKind> {
        self.sheets.get(place).map(|sheet| sheet.kind)
    }

    /// The place of the page that one is below.
    fn above(&self, place: usize) -> Option<usize> {
        self.tree
            .place(self.tree.notes().get(place)?.parent.as_ref()?)
    }

    /// The address of a page of this export, as the tree has it. Notion has its own, and the way to a file.
    fn in_app(&self, address: &str) -> Option<String> {
        let id = NoteId::parse(&in_address(&address.replace("%20", " "))?).ok()?;
        self.tree.place(&id)?;
        Some(format!("#root/{id}"))
    }

    /// Whether an address is that of a page of this export, as Notion has it on the web.
    #[must_use]
    pub fn is_own(&self, address: &str) -> bool {
        self.in_app(address).is_some()
    }

    /// What an address in the text of a page leads to.
    #[must_use]
    pub fn leads(&self, from: usize, address: &str) -> NotionLead {
        let Some(note) = self.tree.notes().get(from) else {
            return NotionLead::Nowhere;
        };
        let address = self.in_app(address).unwrap_or_else(|| address.to_owned());
        self.with_links(note, |links| match links.resolve(&address) {
            Address::Note { note, .. } => {
                let place = self.tree.place(&note.id);
                place.map_or(NotionLead::Nowhere, NotionLead::Page)
            }
            Address::File(file) => NotionLead::File(file),
            Address::SkippedNote(_)
            | Address::Elsewhere { .. }
            | Address::External(_)
            | Address::SamePage(_)
            | Address::MissingAttachment
            | Address::Unknown
            | Address::Unsafe => NotionLead::Nowhere,
        })
    }

    /// What a row has in the columns of its database.
    #[must_use]
    pub fn row(&self, table: usize, row: usize) -> RowSays {
        let find = |id: &str| self.tree.place(&NoteId::parse(id).ok()?);
        let table = self.tables.get(table);
        table.map(|table| table.row(row, &find)).unwrap_or_default()
    }

    #[must_use]
    pub fn archive(&self) -> &Archive<R> {
        &self.archive
    }

    /// The pages, parents before what is below them and siblings in their order.
    #[must_use]
    pub fn tree(&self) -> &NoteTree {
        &self.tree
    }

    #[must_use]
    pub fn sheet(&self, place: usize) -> Option<&NotionSheet> {
        self.sheets.get(place)
    }

    #[must_use]
    pub fn tables(&self) -> &[Table] {
        &self.tables
    }

    /// How many files stay out because they are hidden: those that systems put beside others.
    #[must_use]
    pub fn hidden(&self) -> usize {
        let ignored = self.archive.ignored().iter();
        self.hidden + ignored.filter(|entry| is_hidden(&entry.name)).count()
    }

    /// The files that somebody would miss and that stay out, each with the reason.
    pub fn unusable(&self) -> impl Iterator<Item = &IgnoredEntry> {
        let ignored = self.archive.ignored().iter();
        ignored.filter(|entry| !is_hidden(&entry.name))
    }

    /// How much memory this takes, about.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.tree.held_bytes() + self.archive.held_bytes()
    }
}

/// What is around a page of an export.
struct Beside<'e, R> {
    export: &'e NotionExport<R>,
    place: usize,
}

impl<R> Beside<'_, R> {
    /// The database that one of these ids is of, or a row of it.
    fn by_ids(&self, ids: &[String]) -> Option<usize> {
        let export = self.export;
        ids.iter().find_map(|id| {
            let place = export.place(id)?;
            match export.kind(place)? {
                NotionKind::Database(_) => Some(place),
                NotionKind::Row(..) => export.above(place),
                NotionKind::Page | NotionKind::Folder | NotionKind::Files => None,
            }
        })
    }

    /// The one below this page that is called so, if there is only one.
    fn by_title(&self, title: &str) -> Option<usize> {
        // A page can show very many, in an export of very many pages.
        let known = self.export.by_title.get(&(self.place, title.to_owned()));
        known.copied().flatten().filter(|_| !title.is_empty())
    }
}

impl<R> Pages for Beside<'_, R> {
    fn has_head(&self) -> bool {
        let sheet = self.export.sheets.get(self.place);
        sheet.is_none_or(|sheet| !sheet.is_unread)
    }

    fn address(&self, address: &str) -> Option<String> {
        self.export.in_app(address)
    }

    fn database(&self, shown: &ShownRows) -> Option<ShownDatabase> {
        let place = self
            .by_ids(&shown.ids)
            .or_else(|| self.by_title(&shown.title))?;
        let note = self.export.tree.notes().get(place)?;
        Some(ShownDatabase {
            id: note.id.clone(),
            title: note.title.to_string(),
            is_own: self.export.above(place) == Some(self.place),
        })
    }
}
