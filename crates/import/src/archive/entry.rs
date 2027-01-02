//! One file of an archive: where it is, and its content as a stream.
//!
//! The ZIP library reads the directory. What it keeps of an entry would take half a kilobyte each, and an export
//! can have 200,000, so only what is needed to find and to check the content stays.

use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Take};

use flate2::read::DeflateDecoder;
use time::{Date, Month, Time};
use zip::CompressionMethod;
use zip::read::ZipFileEntry;

use super::part::Lies;

/// What stands in front of the content: a signature, 22 bytes that the directory says as well, and the lengths of a
/// name and of further fields, which follow.
const HEADER_BYTES: usize = 30;
const SIGNATURE: [u8; 4] = [0x50, 0x4b, 0x03, 0x04];

/// Where an entry is, and what the directory says of it.
#[derive(Debug, Clone, Copy)]
pub(super) struct Entry {
    header_at: u64,
    packed_bytes: u64,
    pub(super) size: u64,
    checksum: u32,
    packing: Packing,
    modified: Option<i64>,
    /// Which part of the archive it is in: see [`super::part`].
    part: u16,
}

/// How the content is packed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Packing {
    Stored,
    Deflated,
    /// In a way that this reader leaves out. Trilium uses none, but somebody may have packed the files again.
    Unknown,
}

impl Entry {
    pub(super) fn new(entry: &ZipFileEntry<'_>, part: u16) -> Self {
        Self {
            part,
            header_at: entry.header_start(),
            packed_bytes: entry.compressed_size(),
            size: entry.size(),
            checksum: entry.crc32(),
            modified: modified(entry),
            packing: if entry.compression() == CompressionMethod::Stored {
                Packing::Stored
            } else if entry.compression() == CompressionMethod::Deflated {
                Packing::Deflated
            } else {
                Packing::Unknown
            },
        }
    }
}

/// When the file was changed last, in seconds since 1970. The directory of a ZIP says it without a time zone, and it is
/// taken for UTC: that is no more than half a day beside it.
fn modified(entry: &ZipFileEntry<'_>) -> Option<i64> {
    let local = entry.last_modified()?;
    let month = Month::try_from(local.month()).ok()?;
    let date = Date::from_calendar_date(local.year().into(), month, local.day()).ok()?;
    let time = Time::from_hms(local.hour(), local.minute(), local.second()).ok()?;
    Some(date.with_time(time).assume_utc().unix_timestamp())
}

impl Entry {
    pub(super) fn modified(&self) -> Option<i64> {
        self.modified
    }

    /// Its size and its checksum in one number: another content has another one, nearly always.
    pub(super) fn sum(&self) -> i64 {
        let (sum, size) = (self.checksum.to_be_bytes(), self.size.to_be_bytes());
        let [.., s0, s1, s2, s3] = size;
        let [c0, c1, c2, c3] = sum;
        i64::from_be_bytes([c0, c1, c2, c3, s0, s1, s2, s3])
    }

    pub(super) fn may_be_same(&self, other: &Self) -> bool {
        (self.size, self.checksum) == (other.size, other.checksum)
    }

    /// Where it is in the archive: the part, and the place in that.
    pub(super) fn place(&self) -> (u16, u64) {
        (self.part, self.header_at)
    }

    pub(super) fn is_stored(&self) -> bool {
        self.packing == Packing::Stored
    }

    /// Where its bytes are, as they are packed. Leaves the reader at their beginning.
    pub(super) fn lies<R: Read + Seek>(&self, reader: &mut R) -> io::Result<Lies> {
        reader.seek(SeekFrom::Start(self.header_at))?;
        let mut header = [0; HEADER_BYTES];
        reader.read_exact(&mut header)?;
        let [s0, s1, s2, s3, .., n0, n1, f0, f1] = header;
        if [s0, s1, s2, s3] != SIGNATURE {
            return Err(damaged("there is no file where the directory says"));
        }
        let further = u16::from_le_bytes([n0, n1]).into();
        let further = i64::saturating_add(further, u16::from_le_bytes([f0, f1]).into());
        Ok(Lies {
            at: reader.seek(SeekFrom::Current(further))?,
            packed: self.packed_bytes,
            size: self.size,
        })
    }

    pub(super) fn is_readable(&self) -> bool {
        self.packing != Packing::Unknown
    }

    /// Its content, unpacked and checked.
    pub(super) fn open<'a, R: Read + Seek>(
        &self,
        reader: &'a mut R,
    ) -> io::Result<EntryReader<'a, R>> {
        self.lies(reader)?;
        let packed = reader.take(self.packed_bytes);
        Ok(EntryReader {
            content: match self.packing {
                Packing::Stored => Content::Stored(packed),
                Packing::Deflated => Content::Deflated(Box::new(DeflateDecoder::new(packed))),
                Packing::Unknown => return Err(ErrorKind::Unsupported.into()),
            },
            left: self.size,
            checksum: crc32fast::Hasher::new(),
            expected: self.checksum,
        })
    }
}

/// An error that says that the bytes are bad, as opposed to unavailable.
fn damaged(why: &'static str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, why)
}

/// The content of an entry. Its end is only reached if it has the size and the checksum of the directory. Otherwise
/// that is an error, and what was read before must be discarded.
#[derive(Debug)]
pub(super) struct EntryReader<'a, R> {
    content: Content<'a, R>,
    left: u64,
    checksum: crc32fast::Hasher,
    expected: u32,
}

#[derive(Debug)]
enum Content<'a, R> {
    Stored(Take<&'a mut R>),
    Deflated(Box<DeflateDecoder<Take<&'a mut R>>>),
}

impl<R: Read> Read for EntryReader<'_, R> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if buffer.is_empty() {
            return Ok(0);
        }
        let read = match &mut self.content {
            Content::Stored(content) => content.read(buffer)?,
            Content::Deflated(content) => content.read(buffer)?,
        };
        if read == 0 {
            let is_whole = self.left == 0 && self.checksum.clone().finalize() == self.expected;
            return match is_whole {
                true => Ok(0),
                false => Err(damaged("it ends early, or is another one than was packed")),
            };
        }
        self.checksum.update(buffer.get(..read).unwrap_or_default());
        // A directory that lies about the size may not smuggle out more.
        let left = self
            .left
            .checked_sub(u64::try_from(read).unwrap_or(u64::MAX));
        self.left = left.ok_or_else(|| damaged("there is more than the directory says"))?;
        Ok(read)
    }
}
