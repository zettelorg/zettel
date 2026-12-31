//! The files for Zettel in an archive. Whoever wants one says how much memory there is for it, and gets it as a [`Metered`],
//! which is read by nothing that does not count what it takes. There is no other way to them from here.

use std::io::{Read, Seek, Write};

use zettel_export::{EntryPath as ExportPath, Metered, PageNotRead, PageRoom};

use super::{Lack, is_for_zettel};
use crate::archive::{Archive, ArchiveError, EntryPath};

fn only_records(mut paths: Vec<EntryPath>) -> Vec<EntryPath> {
    paths.retain(|path| is_for_zettel(path.as_str()));
    paths
}

#[derive(Debug)]
pub(super) struct Records<R>(Archive<R>);

impl<R> Records<R> {
    pub(super) fn new(archive: Archive<R>) -> Self {
        Self(archive)
    }

    /// For whatever the archive says without being read.
    pub(super) fn archive(&self) -> &Archive<R> {
        &self.0
    }

    /// The files of all pages, in the order that they are in the archive.
    pub(super) fn of_pages(&self) -> Vec<EntryPath> {
        only_records(self.0.paths_in(ExportPath::PAGES))
    }

    /// Those that are larger than anything that is read.
    pub(super) fn too_large(&self) -> Vec<EntryPath> {
        only_records(self.0.oversized_in(ExportPath::PAGES))
    }
}

impl<R: Read + Seek> Records<R> {
    pub(super) fn json<T>(
        &mut self,
        record: &EntryPath,
        room: PageRoom,
        take: impl FnOnce(Metered<'_>) -> Result<T, PageNotRead>,
    ) -> Result<T, Unread> {
        let stream = self
            .0
            .stream(record, |json, _names| take(Metered::new(json, room)));
        read(record, stream)
    }

    /// A file of a page, which is copied and never looked at.
    pub(super) fn copy_to(
        &mut self,
        entry: &EntryPath,
        out: &mut impl Write,
    ) -> Result<u64, ArchiveError> {
        self.0.copy_to(entry, out)
    }
}

/// Why something of a page could not be read.
pub(super) enum Unread {
    Lack(Lack),
    NoRoom,
    /// Nothing else of the archive can be read either.
    Archive(ArchiveError),
}

/// What came of reading a file for Zettel.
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
    Err(match lack_of(error) {
        Ok(lack) => Unread::Lack(lack),
        Err(error) => Unread::Archive(error),
    })
}

/// What is wrong with the one file that this error is about, or the error if nothing else can be read either.
pub(crate) fn lack_of(error: ArchiveError) -> Result<Lack, ArchiveError> {
    match error {
        ArchiveError::Unsupported { .. } => Ok(Lack::UnknownPacking),
        ArchiveError::Invalid { .. }
        | ArchiveError::NotFound { .. }
        | ArchiveError::Encrypted { .. }
        | ArchiveError::Corrupt { .. } => Ok(Lack::Damaged),
        other @ (ArchiveError::TooManyEntries { .. }
        | ArchiveError::EntryTooLarge { .. }
        | ArchiveError::TotalTooLarge { .. }
        | ArchiveError::ExpansionTooHigh { .. }
        | ArchiveError::NamesTooLong { .. }
        | ArchiveError::UnsafePath { .. }
        | ArchiveError::DuplicateEntry { .. }
        | ArchiveError::ReadTooMuch
        | ArchiveError::Read(_)
        | ArchiveError::Write(_)) => Err(other),
    }
}
