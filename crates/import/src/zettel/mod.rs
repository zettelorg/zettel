//! An export of Zettel itself, which another workspace or another server has made: `docs/export.md` describes it.
//!
//! What the pages are is read from the files for Zettel, by the types that wrote them, and never from the Markdown or
//! HTML beside them. The ids in there mean what they name within the archive, and nothing else: whoever makes pages of it
//! gives them ids of their own.

mod names;
mod records;
mod sheets;

use std::collections::HashMap;
use std::io::{Read, Seek, Write};

use zettel_api::{
    Block, DisplayName, FileId, FileName, PageId, PageProperty, PropertyId, Tag, TagId, TagName,
    UserId,
};
use zettel_export::{
    DatabasePieces, EntryPath as ExportPath, Manifest, Metered, PagePieces, PageRecord, PageRoom,
    ThreadRecord,
};

use crate::archive::{Archive, ArchiveError, EntryPath};
use crate::error::ImportError;
use crate::foreign::Foreign;
use crate::limits::Limits;
use crate::tree::MetaError;

pub(crate) use self::records::lack_of;
use self::records::{Records, Unread};
use self::sheets::{Gathered, sheets};
pub use self::sheets::{Moved, Sheet, SheetId};

/// What stands at the top of an archive for people.
const FOR_PEOPLE: [&str; 2] = [ExportPath::INDEX, ExportPath::LEFT_OUT];

/// Whether an entry is a file for Zettel. These are not files that somebody has put on a page, so they can be longer.
pub(crate) fn is_for_zettel(name: &str) -> bool {
    let is_record =
        name.starts_with(ExportPath::PAGES) && name.ends_with(ExportPath::RECORD_ENDING);
    name == ExportPath::MANIFEST || is_record
}

/// Whether an entry is one of the texts that an export of Zettel is made of, and no file that somebody has put on a page.
/// Those are never packed.
pub(crate) fn is_text(name: &str) -> bool {
    let is_page = name.ends_with(".md") || name.ends_with(".html");
    is_for_zettel(name) || is_page || FOR_PEOPLE.contains(&name)
}

/// Why an archive with a manifest is not read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ZettelError {
    /// The manifest is damaged, or something else.
    #[error("`zettel/export.json` is not the manifest of an export")]
    NotRead,
    /// This version could get it wrong.
    #[error("the export was made by a later version of Zettel")]
    Newer,
}

/// Why there is nothing of a page but that it was there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Lack {
    /// It went away while the export was made.
    #[error("the export does not have the page")]
    Gone,
    #[error("the file of the page is damaged")]
    Damaged,
    #[error("the file of the page is packed in an unknown way")]
    UnknownPacking,
    #[error("the file of the page is over the limit")]
    TooLarge,
}

/// A page that the export names and that cannot be made from it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    /// As the archive has it, which can be anything.
    pub id: String,
    /// Empty if nobody knows.
    pub title: String,
    /// Why.
    pub lack: Lack,
}

/// A file of a page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFile {
    /// Its id where it comes from.
    pub id: Foreign<FileId>,
    /// Its own name.
    pub name: FileName,
    /// Whether a page shows it as a picture.
    pub is_image: bool,
    /// Where its bytes are. The archive may not have them.
    pub entry: EntryPath,
}

/// What is on a page of the file, what it has of properties, and what was said about it. All that it names is of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pieces {
    /// `None` for a page whose content could not be read when it was exported.
    pub blocks: Option<Foreign<Vec<Block>>>,
    /// Its values, and of a row the columns that it has none of.
    pub properties: Foreign<Vec<PageProperty>>,
    /// How many properties the file has beside those.
    pub properties_left_out: usize,
    /// `None` for a page that is no database.
    pub database: Option<Foreign<DatabasePieces>>,
    /// Oldest first.
    pub threads: Foreign<Vec<ThreadRecord>>,
    /// How many comments the file has beside those.
    pub comments_left_out: usize,
    /// Something in the file is damaged after the content.
    pub is_damaged: bool,
}

impl From<PagePieces> for Pieces {
    fn from(read: PagePieces) -> Self {
        Self {
            blocks: read.blocks.map(Foreign::new),
            properties: Foreign::new(read.properties),
            properties_left_out: read.properties_left_out,
            database: read.database.map(Foreign::new),
            threads: Foreign::new(read.threads),
            comments_left_out: read.comments_left_out,
            is_damaged: read.is_damaged,
        }
    }
}

/// An export of Zettel whose archive has been vetted, with what it says of each page. What is on the pages is read one at
/// a time.
#[derive(Debug)]
pub struct ZettelExport<R> {
    records: Records<R>,
    sheets: Vec<Sheet>,
    missing: Vec<Missing>,
    files: Vec<PageFile>,
    by_page: HashMap<Foreign<PageId>, usize>,
    by_file: HashMap<Foreign<FileId>, usize>,
    by_entry: HashMap<EntryPath, usize>,
    /// The database that each of its properties belongs to.
    by_property: HashMap<Foreign<PropertyId>, Foreign<PageId>>,
    /// See [`ZettelExport::stray`].
    strays: HashMap<Foreign<PropertyId>, usize>,
    tags: HashMap<TagId, Tag>,
    people: HashMap<UserId, DisplayName>,
    held_bytes: usize,
}

impl<R: Read + Seek> ZettelExport<R> {
    /// Reads what an archive that was vetted says of its pages.
    ///
    /// # Errors
    ///
    /// [`ImportError::Zettel`], [`ImportError::Meta`] if there are more pages or files than the limits allow, and
    /// [`ImportError::Archive`] if the archive can no longer be read.
    pub fn of(archive: Archive<R>, limits: &Limits) -> Result<Self, ImportError> {
        let most_held = limits.max_held_bytes.saturating_sub(archive.held_bytes());
        let mut records = Records::new(archive);
        let (manifest, held) = manifest(&mut records, PageRoom::of(most_held))?;
        let mut gathered = Gathered::within(most_held, (&manifest, held))?;
        for record in records.too_large() {
            gathered.missing(&record, Lack::TooLarge)?;
        }
        for record in records.of_pages() {
            let room = PageRoom::of(gathered.left());
            match records.json(&record, room, PageRecord::read_head) {
                Ok(head) => gathered.page(record, head, records.archive())?,
                Err(Unread::Lack(lack)) => gathered.missing(&record, lack)?,
                Err(Unread::NoRoom) => return Err(MetaError::TooManyDetails.into()),
                Err(Unread::Archive(error)) => return Err(error.into()),
            }
        }
        let (missing, files, held_bytes) = (gathered.missing, gathered.files, gathered.held_bytes);
        let by_property = gathered.by_property;
        let strays = gathered.names.strays(&by_property);
        let sheets = sheets(gathered.pages, &manifest);
        let by_page = sheets.iter().enumerate();
        let by_page = by_page.filter_map(|(place, sheet)| match sheet.id {
            SheetId::Page(page) => Some((page, place)),
            SheetId::Space(_) => None,
        });
        let mut by_file = HashMap::with_capacity(files.len());
        let mut by_entry = HashMap::with_capacity(files.len());
        for (place, file) in files.iter().enumerate() {
            by_file.entry(file.id).or_insert(place);
            by_entry.entry(file.entry.clone()).or_insert(place);
        }
        Ok(Self {
            by_page: by_page.collect(),
            by_file,
            by_entry,
            by_property,
            strays,
            sheets,
            missing,
            files,
            tags: manifest.tags.into_iter().map(|tag| (tag.id, tag)).collect(),
            people: (manifest.people.into_iter())
                .map(|person| (person.user_id, person.display_name))
                .collect(),
            records,
            held_bytes,
        })
    }

    /// What is on a page, with what is said about it, in the memory that `room` says. `Ok(None)` if there is nothing of it
    /// that can be read.
    ///
    /// # Errors
    ///
    /// [`ImportError::NoRoom`], or [`ImportError::Archive`] if the archive can no longer be read.
    pub fn page(&mut self, place: usize, room: PageRoom) -> Result<Option<Pieces>, ImportError> {
        let Some(record) = self.sheets.get(place).and_then(|it| it.record.clone()) else {
            return Ok(None);
        };
        match self.records.json(&record, room, PageRecord::read_pieces) {
            Ok(pieces) => Ok(Some(pieces.into())),
            Err(Unread::Lack(_)) => Ok(None),
            Err(Unread::NoRoom) => Err(ImportError::NoRoom {
                needs: room.all.saturating_mul(2),
            }),
            Err(Unread::Archive(error)) => Err(error.into()),
        }
    }

    /// What a page has beside its content, for one whose content cannot be on a page: its properties and what was said about it,
    /// as much as there is room for, and how much there is beside that. Nobody waits for more memory for it, and without any it
    /// only counts.
    ///
    /// # Errors
    ///
    /// [`ImportError::Archive`] if the archive can no longer be read.
    pub fn beside_content(
        &mut self,
        place: usize,
        room: usize,
    ) -> Result<Option<Pieces>, ImportError> {
        let Some(record) = self.sheets.get(place).and_then(|it| it.record.clone()) else {
            return Ok(None);
        };
        let read = |json: Metered<'_>| Ok(PageRecord::read_beside_content(json));
        match self.records.json(&record, PageRoom::of(room), read) {
            Ok(pieces) => Ok(Some(pieces.into())),
            Err(Unread::Lack(_) | Unread::NoRoom) => Ok(None),
            Err(Unread::Archive(error)) => Err(error.into()),
        }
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
        self.records.copy_to(entry, out)
    }
}

impl<R> ZettelExport<R> {
    /// The archive the export came in.
    #[must_use]
    pub fn archive(&self) -> &Archive<R> {
        self.records.archive()
    }

    /// Every page of the export, parents before children and siblings in their order. In an export of a workspace each space
    /// that has pages is one of them.
    #[must_use]
    pub fn sheets(&self) -> &[Sheet] {
        &self.sheets
    }

    /// The pages that the export names and does not have.
    #[must_use]
    pub fn missing(&self) -> &[Missing] {
        &self.missing
    }

    /// Where a page is among [`Self::sheets`], by its id in the export.
    #[must_use]
    pub fn place(&self, page: Foreign<PageId>) -> Option<usize> {
        self.by_page.get(&page).copied()
    }

    /// The files of a page.
    #[must_use]
    pub fn files_of(&self, sheet: &Sheet) -> &[PageFile] {
        self.files.get(sheet.files.clone()).unwrap_or_default()
    }

    /// A file of any page of the export.
    #[must_use]
    pub fn file(&self, file: Foreign<FileId>) -> Option<&PageFile> {
        self.files.get(*self.by_file.get(&file)?)
    }

    /// The file whose bytes are there.
    #[must_use]
    pub fn file_at(&self, entry: &EntryPath) -> Option<&PageFile> {
        self.files.get(*self.by_entry.get(entry)?)
    }

    /// The tags of a page, as far as the export knows them.
    pub fn tags_of<'a>(&'a self, sheet: &'a Sheet) -> impl Iterator<Item = &'a Tag> {
        sheet.tags.iter().filter_map(|tag| self.tags.get(tag))
    }

    /// What a tag is called.
    #[must_use]
    pub fn tag(&self, tag: Foreign<TagId>) -> Option<&TagName> {
        Some(&self.tags.get(tag.get())?.name)
    }

    /// The database that a property belongs to, if the export has it.
    #[must_use]
    pub fn home_of(&self, property: Foreign<PropertyId>) -> Option<Foreign<PageId>> {
        self.by_property.get(&property).copied()
    }

    /// Of a property that belongs neither to the workspace of the export nor to a database in it, or of which the export does
    /// not say it: how many others of the export are to have its name before it.
    #[must_use]
    pub fn stray(&self, property: Foreign<PropertyId>) -> Option<usize> {
        self.strays.get(&property).copied()
    }

    /// Every tag that the export knows, also one that only a filter names.
    pub fn tags(&self) -> impl Iterator<Item = &Tag> {
        self.tags.values()
    }

    /// Whether a page of the export is a database.
    #[must_use]
    pub fn is_database(&self, page: Foreign<PageId>) -> bool {
        let sheet = self.place(page).and_then(|place| self.sheets.get(place));
        sheet.is_some_and(|sheet| sheet.is_database)
    }

    /// How many tags of a page the export has no name for: one that was made while it ran, for a server up to 0.3.0.
    #[must_use]
    pub fn unknown_tags(&self, sheet: &Sheet) -> usize {
        let tags = sheet.tags.iter();
        tags.filter(|tag| !self.tags.contains_key(tag)).count()
    }

    /// What somebody is called.
    #[must_use]
    pub fn person(&self, person: Foreign<UserId>) -> Option<&DisplayName> {
        self.people.get(person.get())
    }

    /// How many files there are that belong to no page, and that no export has.
    #[must_use]
    pub fn unknown_files(&self) -> usize {
        let files = self.files.iter().map(|file| &file.entry);
        let texts = self.sheets.iter().filter_map(|sheet| sheet.text.as_ref());
        let known: std::collections::HashSet<&EntryPath> = files.chain(texts).collect();
        let is_unknown = |path: &&EntryPath| {
            let name = path.as_str();
            !known.contains(path) && !is_for_zettel(name) && !FOR_PEOPLE.contains(&name)
        };
        self.archive().paths().filter(is_unknown).count()
    }

    /// How much memory this takes, about.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.held_bytes + self.archive().held_bytes()
    }
}

fn manifest<R: Read + Seek>(
    records: &mut Records<R>,
    room: PageRoom,
) -> Result<(Manifest, usize), ImportError> {
    let path = EntryPath::parse(ExportPath::MANIFEST).map_err(|_problem| ZettelError::NotRead)?;
    let is_newer = |json: Metered<'_>| Ok(Manifest::is_newer(json));
    if let Ok(true) = records.json(&path, room, is_newer) {
        return Err(ZettelError::Newer.into());
    }
    match records.json(&path, room, Manifest::read) {
        Ok(read) => Ok(read),
        Err(Unread::Lack(Lack::UnknownPacking)) => {
            let detail = path.to_string();
            Err(ArchiveError::Unsupported { detail }.into())
        }
        Err(Unread::Lack(Lack::Gone | Lack::Damaged | Lack::TooLarge)) => {
            Err(ZettelError::NotRead.into())
        }
        // With more memory it is read.
        Err(Unread::NoRoom) => Err(MetaError::TooManyDetails.into()),
        Err(Unread::Archive(error)) => Err(error.into()),
    }
}
