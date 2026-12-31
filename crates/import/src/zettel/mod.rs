//! An export of Zettel itself, which another workspace or another server has made: `docs/export.md` describes it.
//!
//! What the pages are is read from the files for Zettel, by the types that wrote them, and never from the Markdown or
//! HTML beside them. The ids in there mean what they name within the archive, and nothing else: whoever makes pages of it
//! gives them ids of their own.

mod sheets;

use std::collections::HashMap;
use std::io::{Read, Seek, Write};

use zettel_api::{Block, DisplayName, FileId, FileName, PageId, Tag, TagId, UserId};
use zettel_export::{
    Exported, Manifest, PageNotRead, PagePieces, PageRecord, PageRoom, SpaceRecord, ThreadRecord,
    Why,
};

use crate::archive::{Archive, ArchiveError, EntryPath};
use crate::error::ImportError;
use crate::foreign::Foreign;
use crate::limits::Limits;
use crate::tree::MetaError;

use self::sheets::{Gathered, sheets};
pub use self::sheets::{Moved, Sheet, SheetId};

/// The last entry of every export. An archive without it is not whole.
pub(crate) const MANIFEST: &str = "zettel/export.json";

/// The folder with a file for each page, which is called by its id.
const PAGES: &str = "zettel/pages/";
const ENDING: &str = ".json";

/// What stands at the top of an archive for people.
const FOR_PEOPLE: [&str; 2] = ["index.html", "Left out.txt"];

/// Whether an entry is a file for Zettel. These are not files that somebody has put on a page, so they can be longer.
pub(crate) fn is_for_zettel(name: &str) -> bool {
    name == MANIFEST || (name.starts_with(PAGES) && name.ends_with(ENDING))
}

/// Whether an entry is one of the texts that an export of Zettel is made of, and no file that somebody has put on a page.
/// Those are never packed.
pub(crate) fn is_text(name: &str) -> bool {
    let is_page = name.ends_with(".md") || name.ends_with(".html");
    is_for_zettel(name) || is_page || FOR_PEOPLE.contains(&name)
}

/// What the manifest takes in memory for each byte of it.
const PER_BYTE_OF_MANIFEST: usize = 4;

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

/// What is on a page of the file, and what was said about it. All that it names is of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pieces {
    /// `None` for a page whose content could not be read when it was exported.
    pub blocks: Option<Foreign<Vec<Block>>>,
    /// Oldest first.
    pub threads: Foreign<Vec<ThreadRecord>>,
    /// The file is damaged somewhere in its threads: those before that are here.
    pub lacks_threads: bool,
}

impl From<PagePieces> for Pieces {
    fn from(read: PagePieces) -> Self {
        Self {
            blocks: read.blocks.map(Foreign::new),
            threads: Foreign::new(read.threads),
            lacks_threads: read.lacks_threads,
        }
    }
}

/// An export of Zettel whose archive has been vetted, with what it says of each page. What is on the pages is read one at
/// a time.
#[derive(Debug)]
pub struct ZettelExport<R> {
    archive: Archive<R>,
    sheets: Vec<Sheet>,
    missing: Vec<Missing>,
    files: Vec<PageFile>,
    by_page: HashMap<Foreign<PageId>, usize>,
    by_file: HashMap<Foreign<FileId>, usize>,
    by_entry: HashMap<EntryPath, usize>,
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
    pub fn of(mut archive: Archive<R>, limits: &Limits) -> Result<Self, ImportError> {
        let most_held = limits.max_held_bytes.saturating_sub(archive.held_bytes());
        let manifest = manifest(&mut archive, most_held)?;
        let mut records = archive.paths_in(PAGES);
        records.retain(|path| is_for_zettel(path.as_str()));
        let mut gathered = Gathered::within(most_held, &manifest)?;
        for record in records {
            let head = archive.stream(&record, |json, _names| PageRecord::read_head(json));
            match read(&record, head) {
                Ok(head) => gathered.page(record, head, &archive)?,
                Err(Unread::Lack(lack)) => gathered.missing(&record, lack)?,
                Err(Unread::NoRoom) => return Err(MetaError::TooManyDetails.into()),
                Err(Unread::Archive(error)) => return Err(error.into()),
            }
        }
        let (missing, files, held_bytes) = (gathered.missing, gathered.files, gathered.held_bytes);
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
            sheets,
            missing,
            files,
            tags: manifest.tags.into_iter().map(|tag| (tag.id, tag)).collect(),
            people: (manifest.people.into_iter())
                .map(|person| (person.user_id, person.display_name))
                .collect(),
            archive,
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
        let read_pieces = |json: &mut dyn Read| PageRecord::read_pieces(json, room);
        let pieces = self
            .archive
            .stream(&record, |json, _names| read_pieces(json));
        match read(&record, pieces) {
            Ok(pieces) => Ok(Some(pieces.into())),
            Err(Unread::Lack(_)) => Ok(None),
            Err(Unread::NoRoom) => Err(ImportError::NoRoom {
                needs: room.all.saturating_mul(2),
            }),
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
        self.archive.copy_to(entry, out)
    }
}

impl<R> ZettelExport<R> {
    /// The archive the export came in.
    #[must_use]
    pub fn archive(&self) -> &Archive<R> {
        &self.archive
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
        self.archive.paths().filter(is_unknown).count()
    }

    /// How much memory this takes, about.
    #[must_use]
    pub fn held_bytes(&self) -> usize {
        self.held_bytes + self.archive.held_bytes()
    }
}

/// Why something of a page could not be read.
enum Unread {
    Lack(Lack),
    NoRoom,
    /// Nothing else of the archive can be read either.
    Archive(ArchiveError),
}

/// What came of reading the file of a page.
fn read<T>(
    record: &EntryPath,
    read: Result<Result<T, PageNotRead>, ArchiveError>,
) -> Result<T, Unread> {
    let error = match read {
        Ok(Ok(found)) => return Ok(found),
        Ok(Err(PageNotRead::Damaged(_))) => return Err(Unread::Lack(Lack::Damaged)),
        Ok(Err(PageNotRead::NoRoom)) => return Err(Unread::NoRoom),
        Ok(Err(PageNotRead::Read(error))) => ArchiveError::of_reading(record, error),
        Err(error) => error,
    };
    Err(match error {
        ArchiveError::Unsupported { .. } => Unread::Lack(Lack::UnknownPacking),
        ArchiveError::Invalid { .. }
        | ArchiveError::NotFound { .. }
        | ArchiveError::Encrypted { .. }
        | ArchiveError::Corrupt { .. } => Unread::Lack(Lack::Damaged),
        other @ (ArchiveError::TooManyEntries { .. }
        | ArchiveError::EntryTooLarge { .. }
        | ArchiveError::TotalTooLarge { .. }
        | ArchiveError::ExpansionTooHigh { .. }
        | ArchiveError::NamesTooLong { .. }
        | ArchiveError::UnsafePath { .. }
        | ArchiveError::DuplicateEntry { .. }
        | ArchiveError::ReadTooMuch
        | ArchiveError::Read(_)
        | ArchiveError::Write(_)) => Unread::Archive(other),
    })
}

fn manifest<R: Read + Seek>(
    archive: &mut Archive<R>,
    most_held: usize,
) -> Result<Manifest, ImportError> {
    let path = EntryPath::parse(MANIFEST).map_err(|_problem| ZettelError::NotRead)?;
    let most = most_held / PER_BYTE_OF_MANIFEST;
    let json = match archive.read(&path, most.try_into().unwrap_or(u64::MAX)) {
        // With more memory it is read.
        Err(ArchiveError::EntryTooLarge { .. }) => return Err(MetaError::TooManyDetails.into()),
        Err(ArchiveError::Corrupt { .. }) => return Err(ZettelError::NotRead.into()),
        json => json?,
    };
    if Manifest::is_newer(&json) {
        return Err(ZettelError::Newer.into());
    }
    Ok(Manifest::read(&json).map_err(|_not_read| ZettelError::NotRead)?)
}
