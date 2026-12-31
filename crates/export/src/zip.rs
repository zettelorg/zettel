//! A ZIP as it is made: names and bytes go in, the bytes of the archive come out, and no entry is ever whole in
//! memory.
//!
//! The length of an entry is not known when it begins, so each one is followed by its checksum and sizes (a "data
//! descriptor"), and its data is deflate, which says by itself where it ends. What is packed already, such as a
//! picture, is deflate without compression. Everything is repeated in the directory at the end, which is what
//! programs read: so an archive that was cut off opens nowhere.
//!
//! ZIP64 is used where the old fields are too small, and only there: for an entry that says beforehand that it
//! may have 4 GiB, for an entry that begins after 4 GiB, and for a directory of more than 65,535 entries.

use std::collections::VecDeque;

use crc32fast::Hasher;
use flate2::{Compress, Compression, FlushCompress, Status};

use crate::paths::EntryPath;

const LOCAL: u32 = 0x0403_4b50;
const DESCRIPTOR: u32 = 0x0807_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
const END_64: u32 = 0x0606_4b50;
const LOCATOR_64: u32 = 0x0706_4b50;
/// Bit 3: the checksum and the sizes come after the data. Bit 11: names are UTF-8.
const FLAGS: u16 = 0x0808;
const DEFLATE: u16 = 8;
const VERSION: u16 = 20;
const VERSION_64: u16 = 45;
/// Made on Unix, by the version of the format that has ZIP64.
const MADE_BY: u16 = (3 << 8) | VERSION_64;
/// A file that its owner writes and everybody reads.
const MODE: u32 = 0o100_644 << 16;
/// The extra field with what does not fit.
const EXTRA_64: u16 = 1;
/// From here on an entry is written with long sizes. Below 4 GiB by more than deflate without compression adds.
const LONG_FROM: u64 = 0xF000_0000;
/// How many bytes the directory has for an entry, without its name.
pub(crate) const LISTED: usize = 46;
/// The directory is kept in pieces of this size, so that it never has to be moved to grow, and leaves in them.
const DIRECTORY_PIECE: usize = 64 << 10;
/// How much room the packer is given at a time.
const ROOM: usize = 32 << 10;

/// No entry unpacks to more than so many times what it takes in the archive. A reader takes an entry that does for a
/// bomb, and a page can say the same word a million times: so whatever packs better than this is filled up.
pub const MOST_RATIO: u64 = 100;

/// How much an entry may lack before it is filled up in the middle: what the packer still holds may be enough.
const LATER: u64 = 64 << 10;

/// A piece of deflate with nothing in it: any number of them can stand between two others that begin at a byte.
const NOTHING: [u8; 5] = [0, 0, 0, 0xFF, 0xFF];

/// How the bytes of an entry are kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    /// Made smaller: text.
    Small,
    /// As they are: what is packed already, such as a picture.
    AsItIs,
}

/// Why the archive cannot go on. Each is a fault of whoever writes it, but for the last one.
#[derive(Debug, thiserror::Error)]
pub enum ZipError {
    #[error("an entry is still open")]
    Open,
    #[error("no entry is open")]
    NotOpen,
    #[error("a path in a ZIP has at most 65,535 bytes, not {bytes}")]
    Path { bytes: usize },
    #[error("an entry that was to have {said} bytes has more than 4 GiB")]
    Longer { said: u64 },
    #[error("the bytes could not be packed")]
    Pack(#[from] flate2::CompressError),
}

/// A day and a time as a ZIP has them: to two seconds, without a zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    date: u16,
    time: u16,
}

impl Stamp {
    /// The format has the years 1980 to 2107. Another one becomes the nearest of them.
    #[must_use]
    pub fn of(at: time::OffsetDateTime) -> Self {
        let year = u16::try_from(at.year().clamp(1980, 2107) - 1980).unwrap_or(0);
        let date = (year << 9) | (u16::from(u8::from(at.month())) << 5) | u16::from(at.day());
        let time = (u16::from(at.hour()) << 11)
            | (u16::from(at.minute()) << 5)
            | u16::from(at.second() / 2);
        Self { date, time }
    }
}

/// The entry that is being written.
struct Entry {
    name: Box<str>,
    offset: u64,
    sum: Hasher,
    pack: Pack,
    size: u64,
    /// What it said it would have, and whether that made its sizes long.
    said: u64,
    long: bool,
    /// What it was filled up with: see [`MOST_RATIO`].
    filled: u64,
    /// Bytes that a test says have gone through, without sending them.
    pretended: u64,
}

impl std::fmt::Debug for Entry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut entry = f.debug_struct("Entry");
        entry.field("name", &self.name).field("size", &self.size);
        entry.finish_non_exhaustive()
    }
}

/// A ZIP as it is made: names and bytes go in, the bytes of the archive come out, and no entry is ever whole in
/// memory.
#[derive(Debug)]
pub struct ZipWriter {
    stamp: Stamp,
    /// What nobody has taken yet.
    out: Vec<u8>,
    /// How many bytes were taken.
    taken: u64,
    open: Option<Entry>,
    /// One packer for each way of keeping bytes, used again for every entry: making one takes longer than a
    /// small page does.
    small: Compress,
    as_it_is: Compress,
    /// The directory, as it will be written: 46 bytes and its name for each entry.
    directory: VecDeque<Vec<u8>>,
    /// How long the directory is.
    listed: u64,
    entries: u64,
    /// What comes after the directory, once the archive is finished.
    end: Option<Vec<u8>>,
}

impl ZipWriter {
    #[must_use]
    pub fn new(stamp: Stamp) -> Self {
        Self {
            stamp,
            out: Vec::new(),
            taken: 0,
            open: None,
            small: Compress::new(Compression::default(), false),
            as_it_is: Compress::new(Compression::none(), false),
            directory: VecDeque::new(),
            listed: 0,
            entries: 0,
            end: None,
        }
    }

    fn packer(&mut self, pack: Pack) -> &mut Compress {
        match pack {
            Pack::Small => &mut self.small,
            Pack::AsItIs => &mut self.as_it_is,
        }
    }

    /// The piece of the directory that has room for so many more bytes.
    fn piece(&mut self, bytes: usize) -> &mut Vec<u8> {
        let has_room = |piece: &Vec<u8>| piece.capacity() - piece.len() >= bytes;
        if !self.directory.back().is_some_and(has_room) {
            let piece = Vec::with_capacity(DIRECTORY_PIECE.max(bytes));
            self.directory.push_back(piece);
        }
        let last = self.directory.len() - 1;
        &mut self.directory[last]
    }

    /// Begins an entry. `size` is how many bytes will come, as far as it is known: one that may have 4 GiB is
    /// written in the long form, and the others must stay below that.
    ///
    /// # Errors
    ///
    /// When the one before is not ended, or the path is too long.
    pub fn start(&mut self, path: &EntryPath, pack: Pack, size: u64) -> Result<(), ZipError> {
        if self.open.is_some() {
            return Err(ZipError::Open);
        }
        let name = path.as_str();
        let bytes = name.len();
        let length = u16::try_from(bytes).ok().ok_or(ZipError::Path { bytes })?;
        let long = size >= LONG_FROM;
        let offset = self.written();
        let out = &mut self.out;
        put32(out, LOCAL);
        put16(out, if long { VERSION_64 } else { VERSION });
        put16(out, FLAGS);
        put16(out, DEFLATE);
        put16(out, self.stamp.time);
        put16(out, self.stamp.date);
        // The checksum and both sizes: after the data.
        put32(out, 0);
        put32(out, 0);
        put32(out, 0);
        put16(out, length);
        put16(out, if long { 20 } else { 0 });
        out.extend_from_slice(name.as_bytes());
        if long {
            // It says that the sizes after the data are long. They are not known here either.
            put16(out, EXTRA_64);
            put16(out, 16);
            put64(out, 0);
            put64(out, 0);
        }
        self.packer(pack).reset();
        self.open = Some(Entry {
            name: name.into(),
            offset,
            sum: Hasher::new(),
            pack,
            size: 0,
            said: size,
            long,
            filled: 0,
            pretended: 0,
        });
        Ok(())
    }

    /// The next bytes of the open entry.
    ///
    /// # Errors
    ///
    /// When no entry is open.
    pub fn write(&mut self, bytes: &[u8]) -> Result<(), ZipError> {
        let entry = self.open.as_mut().ok_or(ZipError::NotOpen)?;
        entry.sum.update(bytes);
        entry.size += bytes.len() as u64;
        let packer = match entry.pack {
            Pack::Small => &mut self.small,
            Pack::AsItIs => &mut self.as_it_is,
        };
        pump(packer, bytes, &mut self.out, Until::Read)?;
        entry.fill(packer, &mut self.out, LATER)
    }

    /// Ends the open entry.
    ///
    /// # Errors
    ///
    /// When no entry is open, or it got 4 GiB although it said it would not.
    pub fn end(&mut self) -> Result<(), ZipError> {
        let mut entry = self.open.take().ok_or(ZipError::NotOpen)?;
        let packer = match entry.pack {
            Pack::Small => &mut self.small,
            Pack::AsItIs => &mut self.as_it_is,
        };
        entry.fill(packer, &mut self.out, 0)?;
        pump(packer, &[], &mut self.out, Until::End)?;
        let packed = packer.total_out() + entry.filled + entry.pretended;
        let size = entry.size + entry.pretended;
        let fits = |number: u64| u32::try_from(number).ok().filter(|it| *it < u32::MAX);
        let short = fits(size).zip(fits(packed));
        let sum = entry.sum.finalize();
        let out = &mut self.out;
        put32(out, DESCRIPTOR);
        put32(out, sum);
        match (entry.long, short) {
            (true, _) => {
                put64(out, packed);
                put64(out, size);
            }
            (false, Some((size, packed))) => {
                put32(out, packed);
                put32(out, size);
            }
            (false, None) => return Err(ZipError::Longer { said: entry.said }),
        }
        let listed = Listed {
            name: &entry.name,
            sum,
            packed,
            size,
            offset: entry.offset,
            // A program must know the long form to read this entry at all.
            long: entry.long,
        };
        let stamp = self.stamp;
        let piece = self.piece(listed.length());
        let before = piece.len();
        listed.write(stamp, piece);
        self.listed += (piece.len() - before) as u64;
        self.entries += 1;
        Ok(())
    }

    /// Ends the archive: what is left to [take](Self::take) after this is the directory and its end.
    ///
    /// # Errors
    ///
    /// When an entry is open.
    pub fn finish(&mut self) -> Result<(), ZipError> {
        if self.open.is_some() {
            return Err(ZipError::Open);
        }
        let begins = self.written();
        let length = self.listed;
        let mut end = Vec::new();
        let out = &mut end;
        let entries = u16::try_from(self.entries).ok().filter(|it| *it < u16::MAX);
        let fits = |number: u64| u32::try_from(number).ok().filter(|it| *it < u32::MAX);
        let short = entries.zip(fits(begins)).zip(fits(length));
        if short.is_none() {
            put32(out, END_64);
            put64(out, 44);
            put16(out, MADE_BY);
            put16(out, VERSION_64);
            put32(out, 0);
            put32(out, 0);
            put64(out, self.entries);
            put64(out, self.entries);
            put64(out, length);
            put64(out, begins);
            put32(out, LOCATOR_64);
            put32(out, 0);
            put64(out, begins + length);
            put32(out, 1);
        }
        let ((entries, begins), length) = short.unwrap_or(((u16::MAX, u32::MAX), u32::MAX));
        put32(out, END);
        put16(out, 0);
        put16(out, 0);
        put16(out, entries);
        put16(out, entries);
        put32(out, length);
        put32(out, begins);
        put16(out, 0);
        self.end = Some(end);
        Ok(())
    }

    /// The next bytes of the archive that were made and not taken, or nothing if there are none now. After
    /// [`Self::finish`] the directory comes in the pieces that it was kept in, and is not copied for that.
    pub fn take(&mut self) -> Vec<u8> {
        let out = if !self.out.is_empty() || self.end.is_none() {
            std::mem::take(&mut self.out)
        } else if let Some(piece) = self.directory.pop_front() {
            piece
        } else {
            self.end.replace(Vec::new()).unwrap_or_default()
        };
        self.taken += out.len() as u64;
        out
    }

    /// How many bytes wait to be taken.
    #[must_use]
    pub fn waiting(&self) -> usize {
        let listed: usize = self.directory.iter().map(Vec::len).sum();
        let end = self.end.as_ref().map(|end| end.len() + listed);
        self.out.len() + end.unwrap_or(0)
    }

    /// How many bytes this holds, the directory included, which grows until the end.
    #[must_use]
    pub fn held(&self) -> usize {
        self.out.capacity() + self.directory.iter().map(Vec::capacity).sum::<usize>()
    }

    /// How long the archive is so far.
    #[must_use]
    pub fn written(&self) -> u64 {
        self.taken + self.out.len() as u64
    }

    /// As if so many more bytes had gone through the open entry, which no packing made smaller. An archive
    /// after this is good for its numbers only.
    #[cfg(test)]
    pub(crate) fn pretend(&mut self, bytes: u64) {
        if let Some(entry) = self.open.as_mut() {
            entry.pretended += bytes;
        }
        self.taken += bytes;
    }
}

/// An entry in the directory.
struct Listed<'a> {
    name: &'a str,
    sum: u32,
    packed: u64,
    size: u64,
    offset: u64,
    long: bool,
}

impl Listed<'_> {
    /// How many bytes it has in the directory, at most.
    const fn length(&self) -> usize {
        LISTED + self.name.len() + 4 + 3 * 8
    }

    fn write(&self, stamp: Stamp, out: &mut Vec<u8>) {
        let fits = |number: u64| u32::try_from(number).ok().filter(|it| *it < u32::MAX);
        let (size, packed, offset) = (fits(self.size), fits(self.packed), fits(self.offset));
        // What does not fit is in the extra field, in this order, and the field itself says "look there".
        let long = [
            (size, self.size),
            (packed, self.packed),
            (offset, self.offset),
        ];
        let long = long.iter().filter(|(short, _)| short.is_none());
        let long: Vec<u8> = long.flat_map(|(_, number)| number.to_le_bytes()).collect();
        let needs_64 = self.long || !long.is_empty();
        put32(out, CENTRAL);
        put16(out, MADE_BY);
        put16(out, if needs_64 { VERSION_64 } else { VERSION });
        put16(out, FLAGS);
        put16(out, DEFLATE);
        put16(out, stamp.time);
        put16(out, stamp.date);
        put32(out, self.sum);
        put32(out, packed.unwrap_or(u32::MAX));
        put32(out, size.unwrap_or(u32::MAX));
        // `start` has seen that the name is not longer.
        put16(out, u16::try_from(self.name.len()).unwrap_or(u16::MAX));
        let extra = if long.is_empty() { 0 } else { long.len() + 4 };
        put16(out, u16::try_from(extra).unwrap_or(0));
        // No comment, the first disk, nothing known about the content.
        put16(out, 0);
        put16(out, 0);
        put16(out, 0);
        put32(out, MODE);
        put32(out, offset.unwrap_or(u32::MAX));
        out.extend_from_slice(self.name.as_bytes());
        if !long.is_empty() {
            put16(out, EXTRA_64);
            put16(out, u16::try_from(long.len()).unwrap_or(0));
            out.extend_from_slice(&long);
        }
    }
}

impl Entry {
    /// Fills the entry up if it takes less than [`MOST_RATIO`] allows, by more than `later`.
    fn fill(
        &mut self,
        packer: &mut Compress,
        out: &mut Vec<u8>,
        later: u64,
    ) -> Result<(), ZipError> {
        let least = self.size.div_ceil(MOST_RATIO);
        if least <= packer.total_out() + self.filled + later {
            return Ok(());
        }
        // After this what is there ends with a byte.
        pump(packer, &[], out, Until::Byte)?;
        let lacks = least.saturating_sub(packer.total_out() + self.filled);
        for _ in 0..lacks.div_ceil(NOTHING.len() as u64) {
            out.extend_from_slice(&NOTHING);
            self.filled += NOTHING.len() as u64;
        }
        Ok(())
    }
}

/// How far the packer goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Until {
    /// It has read everything, and can hold on to some of it.
    Read,
    /// All of it is there, and ends with a byte. More can follow.
    Byte,
    /// It is the end of the entry.
    End,
}

/// Packs `input` onto `out`, and as much of what the packer still holds as `until` says.
fn pump(
    pack: &mut Compress,
    input: &[u8],
    out: &mut Vec<u8>,
    until: Until,
) -> Result<(), ZipError> {
    let flush = match until {
        Until::Read => FlushCompress::None,
        Until::Byte => FlushCompress::Sync,
        Until::End => FlushCompress::Finish,
    };
    let mut rest = input;
    loop {
        if out.capacity() - out.len() < ROOM / 2 {
            out.reserve(ROOM);
        }
        let before = pack.total_in();
        let status = pack.compress_vec(rest, out, flush)?;
        let read = usize::try_from(pack.total_in() - before).unwrap_or(rest.len());
        rest = rest.get(read..).unwrap_or_default();
        let done = match status {
            Status::StreamEnd => true,
            Status::Ok | Status::BufError => match until {
                Until::Read => rest.is_empty(),
                Until::End => false,
                // It has more if it has used all the room.
                Until::Byte => out.len() < out.capacity(),
            },
        };
        if done {
            return Ok(());
        }
    }
}

fn put16(out: &mut Vec<u8>, number: u16) {
    out.extend_from_slice(&number.to_le_bytes());
}

fn put32(out: &mut Vec<u8>, number: u32) {
    out.extend_from_slice(&number.to_le_bytes());
}

fn put64(out: &mut Vec<u8>, number: u64) {
    out.extend_from_slice(&number.to_le_bytes());
}

#[cfg(test)]
#[path = "zip_tests.rs"]
mod tests;
