//! The export that an import reads, whichever program has made it.
//!
//! Everything else here asks this and knows no program: how many notes there are, what each is called and where it goes,
//! what is on its pages and which files it has. A further program is one more kind of [`Source`], with a folder beside
//! those of the others, and [`Program::of`] finds out which one an archive is.
//!
//! A note is what becomes a page. Its number is its place in the list, parents before children: see
//! [`ItemOrdinal`].

use std::borrow::Cow;
use std::io::{Read, Seek, Write};
use std::ops::Range;

use time::OffsetDateTime;
use zettel_api::{FileId, ImportId, ImportReport, ItemOrdinal, PageTitle, UserId};
use zettel_db::imports::NewItem;
use zettel_import::{
    Archive, ArchiveError, Asked, EntryPath, Export, ImportError, Limits, NotionExport, Program,
    Vault, ZettelExport,
};

use super::blocks::{Draft, FileContent, WantedFile};
use super::labels::Labelled;
use super::parts::Extras;
use super::session::{Places, index};
use super::tally::Tally;
use super::whole::NoPages;
use super::{notes, notion, trilium, zettel};

/// An export that is open.
#[derive(Debug)]
pub(super) enum Source<R> {
    Trilium(Box<Export<R>>),
    Zettel(Box<ZettelExport<R>>),
    /// A folder of Markdown, also one of Obsidian.
    Notes(Box<Vault<R>>),
    Notion(Box<NotionExport<R>>),
}

/// What is on the page of a note, however much that is.
#[derive(Debug, Default)]
pub(super) struct Content {
    pub(super) draft: Draft,
    pub(super) extras: Extras,
    /// What gets lost of it, beside what the draft says.
    pub(super) tally: Tally,
    /// Whether none of the content was there to be read.
    pub(super) is_lost: bool,
}

/// What the pages of a note depend on beside the export.
#[derive(Debug, Clone, Copy)]
pub(super) struct Beside<'a> {
    pub(super) places: &'a Places,
    /// Which import it is.
    pub(super) import: ImportId,
    /// How large a file may be.
    pub(super) max_file_bytes: u64,
    /// Whoever imports it, if their account is still there.
    pub(super) importer: Option<UserId>,
    /// How much memory it may take.
    pub(super) room: usize,
    /// Whether there will never be more.
    pub(super) is_all: bool,
}

/// What becomes of the comments on a page that has nothing of its content.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Said {
    /// They come along, as far as there is room, and so do the properties of the page.
    Kept,
    /// Both are only counted: it could be one of them that cannot be stored.
    Counted,
}

/// The files with the content of a note as it was exported, for a page that cannot have it.
#[derive(Debug, Default)]
pub(super) struct Originals<'a> {
    pub(super) kept: Vec<&'a EntryPath>,
    /// They are there, and larger than this server takes.
    pub(super) too_large: Vec<&'a EntryPath>,
}

impl<'a> Originals<'a> {
    /// Those of `entries` that the archive has.
    pub(super) fn among<R>(
        archive: &Archive<R>,
        entries: impl IntoIterator<Item = &'a EntryPath>,
        most_bytes: u64,
    ) -> Self {
        let mut originals = Self::default();
        for entry in entries {
            match archive.size_of(entry) {
                Some(size) if size <= most_bytes => originals.kept.push(entry),
                Some(_larger) => originals.too_large.push(entry),
                None => {}
            }
        }
        originals
    }

    /// Puts them at the top of a page. One that stays out leaves its name there.
    pub(super) fn begin(&self, draft: &mut Draft) {
        for entry in &self.too_large {
            draft.begin_without(entry.file_name());
        }
        for entry in &self.kept {
            draft.begin_with(WantedFile {
                id: FileId::generate(),
                name: entry.file_name().to_owned(),
                content: FileContent::Entry((*entry).clone()),
            });
        }
    }
}

/// Whether nobody waits any more for what is computed. Whatever goes through a list that a file has written asks this between
/// two items, because nothing can end it from outside.
pub(super) type IsOver<'a> = &'a dyn Fn() -> bool;

/// The next items to list, and how long what the export says of them is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NextItems {
    pub(super) range: Range<usize>,
    pub(super) raw_bytes: usize,
}

impl<R: Read + Seek> Source<R> {
    /// Vets an archive, and reads what it says of its notes. What comes of it counts only if somebody still waits.
    pub(super) fn open(
        reader: R,
        limits: &Limits,
        is_over: IsOver<'_>,
    ) -> Result<Self, ImportError> {
        let archive = Archive::open(reader, limits)?;
        match Program::of(&archive) {
            Some(Program::Trilium) => Ok(Export::of(archive, limits)?.into()),
            Some(Program::Zettel) => Ok(ZettelExport::of(archive, limits)?.into()),
            Some(Program::Notes) => {
                let now = OffsetDateTime::now_utc();
                Ok(Vault::of(archive, limits, Asked { now, is_over })?.into())
            }
            Some(Program::Notion) => {
                let now = OffsetDateTime::now_utc();
                Ok(NotionExport::of(archive, limits, Asked { now, is_over })?.into())
            }
            None => Err(ImportError::NotAnExport),
        }
    }

    /// Some of the items of the list, as it describes them.
    ///
    /// It ends early once nobody waits for them any more.
    pub(super) fn items(
        &mut self,
        range: Range<usize>,
        is_over: IsOver<'_>,
    ) -> Result<Vec<NewItem>, ImportError> {
        match self {
            Self::Trilium(export) => trilium::items(export, range, is_over),
            Self::Zettel(export) => Ok(zettel::items(export, range, is_over)),
            Self::Notes(vault) => Ok(notes::items(vault, range, is_over)),
            Self::Notion(export) => Ok(notion::items(export, range, is_over)),
        }
    }

    /// What is on the page of a note. `unlinked` says which of its attachments go at the end.
    pub(super) fn content(
        &mut self,
        ordinal: ItemOrdinal,
        unlinked: &[String],
        beside: Beside<'_>,
    ) -> Result<Content, NoPages> {
        match self {
            Self::Trilium(export) => trilium::content(export, ordinal, unlinked, beside),
            Self::Zettel(export) => zettel::content(export, ordinal, unlinked, beside),
            Self::Notes(vault) => notes::content(vault, ordinal, unlinked, beside),
            Self::Notion(export) => notion::content(export, ordinal, unlinked, beside),
        }
    }

    /// The page of a note with nothing of its content but these attachments, and with what was `said` about it.
    pub(super) fn without_content(
        &mut self,
        ordinal: ItemOrdinal,
        unlinked: &[String],
        (said, beside): (Said, Beside<'_>),
    ) -> Result<(Draft, Extras), NoPages> {
        match self {
            // Nobody has said anything there.
            Self::Trilium(export) => {
                let draft = trilium::without_content(export, ordinal, unlinked, beside)?;
                Ok((draft, Extras::default()))
            }
            Self::Zettel(export) => {
                zettel::without_content(export, ordinal, unlinked, (said, beside))
            }
            Self::Notes(vault) => notes::without_content(vault, ordinal, unlinked, beside),
            Self::Notion(export) => notion::without_content(export, ordinal, unlinked, beside),
        }
    }

    /// The attachments of a note that its page does not show, and that are copies of something that it does, by their ids.
    /// Returns how many bytes had to be read for it as well.
    pub(super) fn copies(
        &mut self,
        ordinal: ItemOrdinal,
        files: &[WantedFile],
    ) -> Result<(Vec<String>, u64), ImportError> {
        match self {
            Self::Trilium(export) => trilium::copies(export, ordinal, files),
            // Nobody has put a file there but a person.
            Self::Zettel(_) | Self::Notes(_) | Self::Notion(_) => Ok((Vec::new(), 0)),
        }
    }

    pub(super) fn copy_file(
        &mut self,
        entry: &EntryPath,
        out: &mut impl Write,
    ) -> Result<u64, ArchiveError> {
        match self {
            Self::Trilium(export) => export.copy_file(entry, out),
            Self::Zettel(export) => export.copy_file(entry, out),
            Self::Notes(vault) => vault.copy_file(entry, out),
            Self::Notion(export) => export.copy_file(entry, out),
        }
    }
}

impl<R> Source<R> {
    pub(super) fn archive(&self) -> &Archive<R> {
        match self {
            Self::Trilium(export) => export.archive(),
            Self::Zettel(export) => export.archive(),
            Self::Notes(vault) => vault.archive(),
            Self::Notion(export) => export.archive(),
        }
    }

    pub(super) fn held_bytes(&self) -> usize {
        match self {
            Self::Trilium(export) => export.held_bytes(),
            Self::Zettel(export) => export.held_bytes(),
            Self::Notes(vault) => vault.held_bytes(),
            Self::Notion(export) => export.held_bytes(),
        }
    }

    /// How many items the list has.
    pub(super) fn count(&self) -> usize {
        match self {
            Self::Trilium(export) => trilium::List::new(export).count(),
            Self::Zettel(export) => export.sheets().len() + export.missing().len(),
            Self::Notes(vault) => notes::count(vault),
            Self::Notion(export) => notion::count(export),
        }
    }

    /// The next items after the first `listed`, at most `most`, and as many as say no more than `most_raw` together.
    pub(super) fn next_items(&self, listed: usize, most: usize, most_raw: usize) -> NextItems {
        match self {
            Self::Trilium(export) => trilium::next_items(export, listed, (most, most_raw)),
            Self::Zettel(_) | Self::Notes(_) | Self::Notion(_) => NextItems {
                range: listed..self.count().min(listed.saturating_add(most)),
                raw_bytes: 0,
            },
        }
    }

    /// The report, as far as the list says it: how many files and links there are is found out when the notes are read.
    pub(super) fn report(&self, is_over: IsOver<'_>) -> ImportReport {
        match self {
            Self::Trilium(export) => trilium::List::new(export).report(is_over),
            Self::Zettel(export) => zettel::report(export, is_over),
            Self::Notes(vault) => notes::report(vault, is_over),
            Self::Notion(export) => notion::report(export, is_over),
        }
    }

    /// Whether the texts are not in the format that is read, though the program can export them in it.
    pub(super) fn is_in_wrong_format(&self) -> bool {
        match self {
            Self::Trilium(export) => trilium::List::new(export).is_in_wrong_format(),
            Self::Zettel(_) | Self::Notes(_) | Self::Notion(_) => false,
        }
    }

    /// The id of a note in the program that it comes from.
    pub(super) fn source_id(&self, ordinal: ItemOrdinal) -> Option<Cow<'_, str>> {
        match self {
            Self::Trilium(export) => {
                let note = trilium::note(export, ordinal)?;
                Some(note.id.as_str().into())
            }
            Self::Zettel(export) => {
                let sheet = export.sheets().get(index(ordinal))?;
                Some(zettel::source_id(sheet).into())
            }
            Self::Notes(vault) => Some((&*notes::leaf(vault, index(ordinal))?.id).into()),
            Self::Notion(export) => Some(notion::note(export, index(ordinal))?.id.as_str().into()),
        }
    }

    pub(super) fn title(&self, ordinal: ItemOrdinal) -> Option<PageTitle> {
        match self {
            Self::Trilium(export) => {
                let note = trilium::note(export, ordinal)?;
                Some(PageTitle::nearest(&note.title))
            }
            Self::Zettel(export) => Some(export.sheets().get(index(ordinal))?.title.clone()),
            Self::Notes(vault) => Some(notes::leaf(vault, index(ordinal))?.title.clone()),
            Self::Notion(export) => {
                let note = notion::note(export, index(ordinal))?;
                Some(PageTitle::nearest(&note.title))
            }
        }
    }

    /// What can become its tags.
    pub(super) fn labelled(&self, ordinal: ItemOrdinal) -> Option<Labelled> {
        match self {
            Self::Trilium(export) => trilium::note(export, ordinal).map(trilium::labelled),
            Self::Zettel(export) => {
                let sheet = export.sheets().get(index(ordinal))?;
                Some(zettel::labelled(export, sheet))
            }
            Self::Notes(vault) => notes::leaf(vault, index(ordinal)).map(notes::labelled),
            // What is called so there is a property of one database.
            Self::Notion(_) => Some(Labelled::default()),
        }
    }

    /// How long the text of a note is.
    pub(super) fn text_bytes(&self, ordinal: ItemOrdinal) -> u64 {
        let entry = match self {
            Self::Trilium(export) => trilium::note(export, ordinal).and_then(trilium::text),
            Self::Zettel(export) => {
                let sheet = export.sheets().get(index(ordinal));
                sheet.and_then(|sheet| sheet.record.as_ref())
            }
            Self::Notes(vault) => vault
                .leaves()
                .get(index(ordinal))
                .and_then(|leaf| leaf.note.as_ref()),
            Self::Notion(export) => {
                let note = notion::note(export, index(ordinal));
                note.and_then(|note| note.data_file.as_ref())
            }
        };
        let size = entry.and_then(|entry| self.archive().size_of(entry));
        size.unwrap_or_default()
    }

    /// The attachment that has this file, by its id.
    pub(super) fn attachment_in(&self, entry: &EntryPath) -> Option<String> {
        match self {
            Self::Trilium(export) => {
                let attachment = export.tree().attachment_in(entry)?;
                Some(attachment.id.to_string())
            }
            Self::Zettel(export) => zettel::file_in(export, entry),
            Self::Notes(vault) => Some(vault.file_at(entry)?.id.clone()),
            Self::Notion(export) => Some(export.tree().attachment_in(entry)?.id.to_string()),
        }
    }

    /// The files with the content of a note as it was exported: as far as they are there.
    pub(super) fn originals(&self, ordinal: ItemOrdinal, most_bytes: u64) -> Originals<'_> {
        let entries = match self {
            Self::Trilium(export) => {
                let note = trilium::note(export, ordinal);
                vec![note.and_then(|note| note.data_file.as_ref())]
            }
            Self::Zettel(export) => match export.sheets().get(index(ordinal)) {
                Some(sheet) => zettel::originals(sheet).to_vec(),
                None => Vec::new(),
            },
            Self::Notes(vault) => vec![
                vault
                    .leaves()
                    .get(index(ordinal))
                    .and_then(|leaf| leaf.note.as_ref()),
            ],
            Self::Notion(export) => {
                let note = notion::note(export, index(ordinal));
                vec![note.and_then(|note| note.data_file.as_ref())]
            }
        };
        Originals::among(self.archive(), entries.into_iter().flatten(), most_bytes)
    }

    /// Says which notes earlier imports have made, whatever program they come from: links to those stay.
    pub(super) fn know(&mut self, places: &Places) {
        match self {
            Self::Trilium(export) => trilium::know(export, places),
            // It asks for each when it comes to a link.
            Self::Zettel(_) => {}
            // What it names is in it.
            Self::Notes(_) | Self::Notion(_) => {}
        }
    }
}

impl<R> From<Export<R>> for Source<R> {
    fn from(export: Export<R>) -> Self {
        Self::Trilium(Box::new(export))
    }
}

impl<R> From<Vault<R>> for Source<R> {
    fn from(vault: Vault<R>) -> Self {
        Self::Notes(Box::new(vault))
    }
}

impl<R> From<NotionExport<R>> for Source<R> {
    fn from(export: NotionExport<R>) -> Self {
        Self::Notion(Box::new(export))
    }
}

impl<R> From<ZettelExport<R>> for Source<R> {
    fn from(export: ZettelExport<R>) -> Self {
        Self::Zettel(Box::new(export))
    }
}
