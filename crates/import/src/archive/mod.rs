//! Reading an untrusted ZIP archive.
//!
//! [`Archive::open`] reads only the central directory. It refuses the whole archive when a cap is
//! exceeded or a name is unsafe or ambiguous, so nothing is decompressed until every entry has
//! been vetted. Symlinks, and entries over the size cap for one entry, are left out and listed.
//!
//! A program that writes an export writes no odd one, so there an unsafe entry is an attack. Whoever packs a folder of
//! notes has whatever a system has let them have: one odd file stays out and is listed, and the others are read. Which
//! of the two it is say the names alone ([`Packed`]), before any entry is vetted.

mod entry;
mod error;
mod packed;
mod part;
mod parts;
mod path;

use std::collections::BTreeMap;
use std::io::{BufReader, Read, Seek, SeekFrom, Write};

use zip::read::{Config, ZipFileEntry};
use zip::unstable::read::ZipIterable;

use crate::limits::{Limits, RATIO_FLOOR_BYTES};
use crate::program::Program;
use crate::zettel::{is_for_zettel, is_text};

use packed::{Packed, Whose};

use entry::Entry;
pub use error::ArchiveError;
use part::{Part, PartReader};
pub(crate) use path::EntryDir;
pub use path::{EntryPath, PathProblem};

/// The bits of a Unix mode that hold the file type, and the values accepted there.
const MODE_TYPE_MASK: u32 = 0o170_000;
const MODE_REGULAR: u32 = 0o100_000;

/// A vetted archive, ready to have entries read from it.
#[derive(Debug)]
pub struct Archive<R> {
    reader: R,
    /// One, or the archives in it.
    parts: Vec<Part>,
    entries: Names,
    oversized: BTreeMap<EntryPath, u64>,
    ignored: Vec<IgnoredEntry>,
    guessed_names: usize,
    held_bytes: usize,
    unread_bytes: u64,
}

/// Whether an entry can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EntryState {
    /// It can.
    Present {
        /// Its decompressed size.
        size: u64,
    },
    /// It is over [`Limits::max_entry_bytes`], or over what the reader accepts.
    TooLarge {
        /// Its decompressed size.
        size: u64,
    },
    /// It is packed in a way that this reader does not know.
    UnknownPacking,
    /// The archive does not have it.
    Missing,
}

/// An entry that was left out. It is not an error, and nothing can refer to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IgnoredEntry {
    /// The name as stored, with undecodable bytes replaced.
    pub name: String,
    /// Why it was left out.
    pub reason: IgnoredReason,
}

/// Why an entry was left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoredReason {
    /// A symbolic link.
    Symlink,
    /// A device, socket or pipe.
    SpecialFile,
    /// The name is not UTF-8, so the metadata, which is JSON, cannot refer to it.
    NameNotUtf8,
    /// It is over [`Limits::max_entry_bytes`].
    TooLarge {
        /// Its decompressed size.
        size: u64,
    },
    /// In a folder of notes: no path can have this name.
    UnsafeName,
    /// In a folder of notes: it is over [`Limits::max_expansion_ratio`].
    ExpansionTooHigh,
}

impl<R: Read + Seek> Archive<R> {
    /// Reads the central directory and vets every entry in it.
    ///
    /// # Errors
    /// Any [`ArchiveError`] about the archive as a whole: a cap exceeded, an unsafe or duplicate
    /// name, an encrypted entry, or a file that is not a ZIP archive.
    pub fn open(mut reader: R, limits: &Limits) -> Result<Self, ArchiveError> {
        let archive_bytes = reader.seek(SeekFrom::End(0)).map_err(ArchiveError::Read)?;
        let mut parts = parts::of(&mut reader, limits)?;
        let (mut count, mut packed) = (0, Packed::default());
        for part in &mut parts {
            let mut content = PartReader::new(&mut reader, part);
            let mut listing = ZipIterable::try_new(&mut content, Config::default())?;
            count += listing.len();
            if count > limits.max_entries {
                return Err(ArchiveError::TooManyEntries {
                    count,
                    limit: limits.max_entries,
                });
            }
            for entry in listing.files()? {
                packed.see(&entry?);
            }
        }
        let mut directory = Directory::new(*limits, packed.whose());
        directory.entries.0.reserve_exact(count);
        for (number, part) in (0..).zip(&mut parts) {
            directory.part = number;
            directory.held_bytes = directory.held_bytes.saturating_add(part.held_bytes());
            let mut content = PartReader::new(&mut reader, part);
            let mut listing = ZipIterable::try_new(&mut content, Config::default())?;
            for entry in listing.files()? {
                directory.add(entry?)?;
            }
        }
        if parts.len() > 1 {
            directory.entries.once();
        }
        directory.entries.sort()?;
        directory.check_repetitive()?;
        // Entries may share compressed bytes, so the sum is held against the real file size too.
        let total = directory.total - directory.repetitive;
        directory.check_expansion("all entries together", total, archive_bytes)?;
        if let Some(path) = directory
            .oversized
            .keys()
            .find(|path| directory.entries.get(path).is_some())
        {
            return Err(ArchiveError::DuplicateEntry { path: path.clone() });
        }
        Ok(Self {
            reader,
            parts,
            entries: directory.entries,
            oversized: directory.oversized,
            ignored: directory.ignored,
            guessed_names: directory.guessed_names,
            held_bytes: directory.held_bytes,
            unread_bytes: limits.max_read_bytes,
        })
    }

    /// Reads a whole entry into memory, refusing one larger than `max_bytes`.
    ///
    /// # Errors
    /// [`ArchiveError::EntryTooLarge`], or any error of [`Archive::copy_to`].
    pub fn read(&mut self, path: &EntryPath, max_bytes: u64) -> Result<Vec<u8>, ArchiveError> {
        if let EntryState::TooLarge { size } = self.state(path, max_bytes) {
            return Err(ArchiveError::EntryTooLarge {
                name: path.to_string(),
                size,
                limit: max_bytes,
            });
        }
        let mut bytes = Vec::new();
        self.copy_to(path, &mut bytes)?;
        Ok(bytes)
    }

    /// Streams an entry into `out` and returns its size. The checksum is verified; on an error,
    /// what was already written must be discarded.
    ///
    /// # Errors
    /// [`ArchiveError::NotFound`], [`ArchiveError::Unsupported`], [`ArchiveError::Corrupt`],
    /// [`ArchiveError::ReadTooMuch`], or a read or write failure.
    pub fn copy_to(&mut self, path: &EntryPath, out: &mut impl Write) -> Result<u64, ArchiveError> {
        self.stream(path, |content, _names| copy(content, out, path))?
    }

    /// Hands the content of an entry to `take` as a stream. An error of the stream is for
    /// [`ArchiveError::of_reading`].
    ///
    /// # Errors
    /// [`ArchiveError::NotFound`], [`ArchiveError::Unsupported`], [`ArchiveError::ReadTooMuch`], and what is wrong
    /// with the beginning of the entry.
    pub(crate) fn stream<T>(
        &mut self,
        path: &EntryPath,
        take: impl FnOnce(&mut dyn Read, &Names) -> T,
    ) -> Result<T, ArchiveError> {
        let entry = self
            .entries
            .get(path)
            .ok_or_else(|| ArchiveError::NotFound { path: path.clone() })?;
        // Charged up front: a damaged entry costs time as well.
        self.unread_bytes = self
            .unread_bytes
            .checked_sub(entry.size)
            .ok_or(ArchiveError::ReadTooMuch)?;
        let part = self.parts.get_mut(usize::from(entry.place().0));
        let part = part.ok_or_else(|| ArchiveError::NotFound { path: path.clone() })?;
        let mut reader = PartReader::new(&mut self.reader, part);
        let content = entry.open(&mut reader);
        let content = content.map_err(|error| ArchiveError::of_reading(path, error))?;
        let mut content = BufReader::with_capacity(BUFFER_BYTES, content);
        Ok(take(&mut content, &self.entries))
    }
}

/// The name of the metadata file at the top of every export.
pub(crate) const META_FILE: &str = "!!!meta.json";

/// What the list of all pages is called that some programs add.
const INDEX: &str = "index.html";

/// The files of an archive, sorted by their names. There can be half a million, and a list takes half as much memory as a
/// tree.
#[derive(Debug, Default)]
pub(crate) struct Names(Vec<(EntryPath, Entry)>);

impl Names {
    /// Parts of one export can each have a list of all pages, and a file that two pages show. The first of each stays.
    fn once(&mut self) {
        self.0.sort_by(|(one, _), (other, _)| one.cmp(other));
        self.0.dedup_by(|(path, entry), (before, first)| {
            path == before && (entry.may_be_same(first) || path.file_name() == INDEX)
        });
    }

    /// Has to be done once all of them are there, and before any is looked up.
    fn sort(&mut self) -> Result<(), ArchiveError> {
        self.0
            .sort_unstable_by(|(one, _), (other, _)| one.cmp(other));
        let mut pairs = self.0.windows(2);
        let twice = pairs.find_map(|pair| match pair {
            [(one, _), (other, _)] if one == other => Some(one.clone()),
            _ => None,
        });
        twice.map_or(Ok(()), |path| Err(ArchiveError::DuplicateEntry { path }))
    }

    fn find(&self, path: &EntryPath) -> Option<&(EntryPath, Entry)> {
        let place = self.0.binary_search_by(|(known, _)| known.cmp(path)).ok()?;
        self.0.get(place)
    }

    fn get(&self, path: &EntryPath) -> Option<&Entry> {
        self.find(path).map(|(_, entry)| entry)
    }

    /// The path itself, if there is a file with it: so that its text is in memory once.
    pub(crate) fn known(&self, path: &EntryPath) -> Option<EntryPath> {
        let known = self.find(path);
        known.map(|(known, _)| known.clone())
    }
}

/// How much is unpacked at once.
const BUFFER_BYTES: usize = 32 * 1024;

impl<R> Archive<R> {
    /// The declared decompressed size of an entry, if it exists.
    #[must_use]
    pub fn size_of(&self, path: &EntryPath) -> Option<u64> {
        self.entries.get(path).map(|entry| entry.size)
    }

    /// When a file was changed last, as the archive says it: in seconds since 1970.
    pub(crate) fn modified(&self, path: &EntryPath) -> Option<i64> {
        self.entries.get(path)?.modified()
    }

    /// Where a file is in the archive, so that files can be in the order in which they were put there.
    pub(crate) fn place_of(&self, path: &EntryPath) -> Option<(u16, u64)> {
        self.entries.get(path).map(Entry::place)
    }

    /// A number that is another one for another content, nearly always.
    pub(crate) fn sum(&self, path: &EntryPath) -> Option<i64> {
        self.entries.get(path).map(Entry::sum)
    }

    /// Whether two entries can have the same content: they are as long, and have the same checksum. That is no proof.
    #[must_use]
    pub fn may_be_same(&self, one: &EntryPath, other: &EntryPath) -> bool {
        match (self.entries.get(one), self.entries.get(other)) {
            (Some(one), Some(other)) => one.may_be_same(other),
            _ => false,
        }
    }

    /// Whether the archive has this entry.
    #[must_use]
    pub fn contains(&self, path: &EntryPath) -> bool {
        self.entries.get(path).is_some()
    }

    /// Whether the archive has something of this name, also if it was left out for its size.
    pub(crate) fn has_name(&self, path: &EntryPath) -> bool {
        self.contains(path) || self.oversized.contains_key(path)
    }

    /// The path itself, if there is a file with it: so that its text is in memory once.
    pub(crate) fn known(&self, path: &EntryPath) -> Option<EntryPath> {
        self.entries.known(path)
    }

    /// The files whose names begin with `start`, in the order that they are in the archive: whoever reads all of them goes
    /// through it once.
    pub(crate) fn paths_in(&self, start: &str) -> Vec<EntryPath> {
        let entries = self.entries.0.iter();
        let entries = entries.filter(|(path, _)| path.as_str().starts_with(start));
        let mut entries: Vec<_> = entries.collect();
        entries.sort_unstable_by_key(|(_, entry)| entry.place());
        entries.into_iter().map(|(path, _)| path.clone()).collect()
    }

    /// The same for those that were left out for their size.
    pub(crate) fn oversized_in(&self, start: &str) -> Vec<EntryPath> {
        let paths = self.oversized.keys();
        let paths = paths.filter(|path| path.as_str().starts_with(start));
        paths.cloned().collect()
    }

    /// The size of an entry that was left out for it.
    pub(crate) fn oversized(&self, path: &EntryPath) -> Option<u64> {
        self.oversized.get(path).copied()
    }

    /// Whether an entry can be read, for somebody who accepts at most `max_bytes`.
    #[must_use]
    pub fn state(&self, path: &EntryPath, max_bytes: u64) -> EntryState {
        if let Some(size) = self.oversized.get(path) {
            return EntryState::TooLarge { size: *size };
        }
        match self.entries.get(path) {
            Some(entry) if entry.size > max_bytes => EntryState::TooLarge { size: entry.size },
            Some(entry) if !entry.is_readable() => EntryState::UnknownPacking,
            Some(entry) => EntryState::Present { size: entry.size },
            None => EntryState::Missing,
        }
    }

    /// The names of all files, sorted.
    pub fn paths(&self) -> impl Iterator<Item = &EntryPath> {
        self.entries.0.iter().map(|(path, _)| path)
    }

    /// How many files have names in the letters of an older system, which do not say of which one.
    pub(crate) fn guessed_names(&self) -> usize {
        self.guessed_names
    }

    /// How much memory the directory takes, about.
    pub(crate) fn held_bytes(&self) -> usize {
        self.held_bytes
    }

    /// The entries that were left out.
    #[must_use]
    pub fn ignored(&self) -> &[IgnoredEntry] {
        &self.ignored
    }
}

/// `io::copy`, but telling a failing archive apart from a failing destination.
fn copy(from: &mut dyn Read, out: &mut impl Write, path: &EntryPath) -> Result<u64, ArchiveError> {
    let mut buffer = [0_u8; 16 * 1024];
    let mut copied = 0_u64;
    loop {
        let read = match from.read(&mut buffer) {
            Ok(0) => return Ok(copied),
            Ok(read) => read,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(ArchiveError::of_reading(path, error)),
        };
        let chunk = buffer.get(..read).unwrap_or_default();
        out.write_all(chunk).map_err(ArchiveError::Write)?;
        copied += u64::try_from(chunk.len()).unwrap_or(u64::MAX);
    }
}

/// The central directory as it is being vetted.
struct Directory {
    limits: Limits,
    whose: Whose,
    /// The part that is looked at.
    part: u16,
    entries: Names,
    oversized: BTreeMap<EntryPath, u64>,
    ignored: Vec<IgnoredEntry>,
    held_bytes: usize,
    total: u64,
    /// What the texts of an export of Zettel unpack to that say the same again and again.
    repetitive: u64,
    /// The first of them.
    suspect: Option<ArchiveError>,
    /// How many files of a folder of notes have been taken for what they most likely are.
    guessed_names: usize,
}

impl Directory {
    fn new(limits: Limits, whose: Whose) -> Self {
        Self {
            limits,
            whose,
            part: 0,
            entries: Names::default(),
            oversized: BTreeMap::new(),
            ignored: Vec::new(),
            held_bytes: 0,
            total: 0,
            repetitive: 0,
            suspect: None,
            guessed_names: 0,
        }
    }

    fn is_folder_of_notes(&self) -> bool {
        self.whose.program.is_none()
    }

    fn ignore(&mut self, name: String, reason: IgnoredReason) {
        self.ignored.push(IgnoredEntry { name, reason });
    }

    fn add(&mut self, entry: ZipFileEntry<'static>) -> Result<(), ArchiveError> {
        let stored = String::from_utf8_lossy(entry.name_raw()).into_owned();
        self.held_bytes += size_of::<(EntryPath, Entry)>() + stored.len() + 32;
        if self.held_bytes > self.limits.max_held_bytes {
            let limit = self.limits.max_held_bytes;
            return Err(ArchiveError::NamesTooLong { limit });
        }
        let Some(name) = self.whose.inner(&stored).map(str::to_owned) else {
            return Ok(());
        };
        let name = match self.is_folder_of_notes() {
            true => self.likely_name(name, &entry),
            false => name,
        };
        if let Some(reason) = reason_to_ignore(&entry) {
            let is_guessed = reason == IgnoredReason::NameNotUtf8 && self.is_folder_of_notes();
            if !is_guessed {
                self.ignore(name, reason);
                return Ok(());
            }
            // A folder is no file.
            self.guessed_names += usize::from(!name.ends_with('/'));
        }
        let (plain, is_directory) = match name.strip_suffix('/') {
            Some(plain) => (plain, true),
            None => (name.as_str(), false),
        };
        let path = match EntryPath::parse(plain) {
            Ok(path) => path,
            Err(_problem) if self.is_folder_of_notes() => {
                if !is_directory {
                    self.ignore(name, IgnoredReason::UnsafeName);
                }
                return Ok(());
            }
            Err(problem) => return Err(ArchiveError::UnsafePath { name, problem }),
        };
        if is_directory {
            return Ok(());
        }
        self.add_file(path, (name, &entry))
    }

    fn add_file(
        &mut self,
        path: EntryPath,
        (name, entry): (String, &ZipFileEntry<'_>),
    ) -> Result<(), ArchiveError> {
        if entry.encrypted() {
            return Err(ArchiveError::Encrypted { path });
        }
        if let Some(known) = self.oversized.get(&path) {
            // Parts of one export can each have a file that two pages show.
            return match self.part > 0 && *known == entry.size() {
                true => Ok(()),
                false => Err(ArchiveError::DuplicateEntry { path }),
            };
        }
        match self.check_size(&name, entry) {
            Err(ArchiveError::ExpansionTooHigh { .. }) if self.is_folder_of_notes() => {
                self.ignore(name, IgnoredReason::ExpansionTooHigh);
                return Ok(());
            }
            checked => checked?,
        }
        let size = entry.size();
        if size > self.most(&name) {
            self.oversized.insert(path, size);
            self.ignore(name, IgnoredReason::TooLarge { size });
            return Ok(());
        }
        self.entries.0.push((path, Entry::new(entry, self.part)));
        Ok(())
    }

    /// What a file is most likely called whose name a program for ZIPs has written in its own way: in the letters of an
    /// older system, or with backslashes between its folders.
    fn likely_name(&self, name: String, entry: &ZipFileEntry<'_>) -> String {
        let is_utf8 = std::str::from_utf8(entry.name_raw()).is_ok();
        if is_utf8 && !name.contains('\\') {
            return name;
        }
        entry.name().map_or(name, |name| name.replace('\\', "/"))
    }

    /// How large this entry may be.
    fn most(&self, name: &str) -> u64 {
        if name == META_FILE {
            self.limits.max_meta_bytes
        } else if is_for_zettel(name) {
            self.limits.max_total_bytes
        } else {
            self.limits.max_entry_bytes
        }
    }

    fn check_size(&mut self, name: &str, entry: &ZipFileEntry<'_>) -> Result<(), ArchiveError> {
        let size = entry.size();
        let compressed = entry.compressed_size();
        let checked = self.check_expansion(name, size, compressed);
        let is_ours = self.whose.program == Some(Program::Zettel);
        if is_ours
            && is_text(name)
            && size > compressed.saturating_mul(self.limits.max_expansion_ratio)
        {
            // One over the cap is left out, and is no part of the total either.
            if size <= self.most(name) {
                self.repetitive = self.repetitive.saturating_add(size);
            }
            self.suspect = self.suspect.take().or(checked.err());
        } else {
            checked?;
        }
        // An entry over the cap is left out, so it does not count towards what is unpacked.
        if size > self.most(name) {
            return Ok(());
        }
        self.total = self.total.saturating_add(size);
        if self.total > self.limits.max_total_bytes {
            return Err(ArchiveError::TotalTooLarge {
                limit: self.limits.max_total_bytes,
            });
        }
        Ok(())
    }

    /// Whether the texts of an export of Zettel that say the same again and again are not too much.
    fn check_repetitive(&mut self) -> Result<(), ArchiveError> {
        if self.repetitive <= self.limits.max_repetitive_bytes {
            return Ok(());
        }
        self.suspect.take().map_or(Ok(()), Err)
    }

    fn check_expansion(&self, name: &str, size: u64, compressed: u64) -> Result<(), ArchiveError> {
        let limit = self.limits.max_expansion_ratio;
        if size > RATIO_FLOOR_BYTES && size > compressed.saturating_mul(limit) {
            return Err(ArchiveError::ExpansionTooHigh {
                culprit: name.to_owned(),
                limit,
            });
        }
        Ok(())
    }
}

/// Entries that are left out rather than refused. The raw name is used, not the ZIP library's
/// decoding of it, because that guesses a legacy code page.
fn reason_to_ignore(entry: &ZipFileEntry<'_>) -> Option<IgnoredReason> {
    if entry.is_symlink() {
        return Some(IgnoredReason::Symlink);
    }
    if std::str::from_utf8(entry.name_raw()).is_err() {
        return Some(IgnoredReason::NameNotUtf8);
    }
    let file_type = entry.unix_mode().unwrap_or(0) & MODE_TYPE_MASK;
    let is_plain = entry.is_dir() || file_type == 0 || file_type == MODE_REGULAR;
    (!is_plain).then_some(IgnoredReason::SpecialFile)
}
