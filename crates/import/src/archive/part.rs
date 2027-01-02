//! A ZIP that has nothing in it but other ZIPs, which are the parts of one archive. Notion gives every export like that.
//!
//! A part that was only stored is read where it is. One that was packed once more cannot be read at any place: whatever unpacks
//! it goes from its beginning to its end. So the first way through leaves marks with all that it takes to go on from there
//! ([`Mark`]), and a later look goes from the nearest one. Nothing is kept of the content itself.

use std::fmt;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom};

use miniz_oxide::inflate::TINFLStatus;
use miniz_oxide::inflate::core::inflate_flags::TINFL_FLAG_HAS_MORE_INPUT;
use miniz_oxide::inflate::core::{DecompressorOxide, decompress};

/// How far back a packed text can point, which is how much of it has to be there.
const WINDOW: usize = 32 * 1024;

/// How much is read at once.
const INPUT: usize = 16 * 1024;

/// The most marks of all parts together, and how far they are apart at least.
const MOST_MARKS: u64 = 512;
const LEAST_APART: u64 = 1 << 20;

/// What a mark takes in memory.
const PER_MARK: usize = WINDOW + size_of::<DecompressorOxide>() + size_of::<Mark>();

/// Where a file lies in the archive around it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Lies {
    pub(super) at: u64,
    pub(super) packed: u64,
    pub(super) size: u64,
}

impl Lies {
    /// Goes to a place in it. The archive says where it lies and how long it is, and that can be anything.
    fn seek(self, reader: &mut impl Seek, by: u64) -> io::Result<()> {
        let at = self.at.checked_add(by).ok_or_else(damaged)?;
        reader.seek(SeekFrom::Start(at)).map(drop)
    }
}

#[derive(Debug)]
pub(super) enum Part {
    /// The archive itself.
    Whole,
    Stored(Lies),
    Deflated(Box<Inflated>),
}

impl Part {
    /// One that was packed. `all` is how much the packed ones unpack to together.
    pub(super) fn deflated(lies: Lies, all: u64) -> Self {
        Self::Deflated(Box::new(Inflated {
            lies,
            apart: (all / MOST_MARKS).max(LEAST_APART),
            marks: Vec::new(),
            now: Running::default(),
        }))
    }

    /// How much memory it will take once it was read.
    pub(super) fn held_bytes(&self) -> usize {
        match self {
            Self::Whole | Self::Stored(_) => 0,
            Self::Deflated(inflated) => {
                let marks = 2 + inflated.lies.size / inflated.apart;
                usize::try_from(marks)
                    .unwrap_or(usize::MAX)
                    .saturating_mul(PER_MARK)
            }
        }
    }
}

/// From where the unpacking can go on.
#[derive(Clone)]
struct Mark {
    /// How much is unpacked by then, and how much was taken for it.
    unpacked: u64,
    taken: u64,
    state: Box<DecompressorOxide>,
    window: Box<[u8]>,
}

impl fmt::Debug for Mark {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Mark")
            .field("unpacked", &self.unpacked)
            .field("taken", &self.taken)
            .finish_non_exhaustive()
    }
}

impl Default for Mark {
    fn default() -> Self {
        Self {
            unpacked: 0,
            taken: 0,
            state: Box::default(),
            window: vec![0; WINDOW].into(),
        }
    }
}

/// The unpacking, where it is now.
#[derive(Debug, Default)]
struct Running {
    at: Mark,
    /// How much of what was unpacked last is still in the window. All of it ends at [`Mark::unpacked`].
    fresh: usize,
    input: Vec<u8>,
    used: usize,
    is_over: bool,
}

/// A part that was packed.
#[derive(Debug)]
pub(super) struct Inflated {
    lies: Lies,
    apart: u64,
    /// Each further on than the one before it.
    marks: Vec<Mark>,
    now: Running,
}

fn damaged() -> io::Error {
    io::Error::new(ErrorKind::InvalidData, "a part of the archive is damaged")
}

impl Running {
    fn from(mark: &Mark) -> Self {
        Self {
            at: mark.clone(),
            ..Self::default()
        }
    }

    /// Where the fresh bytes begin.
    fn begins(&self) -> u64 {
        self.at.unpacked - self.fresh as u64
    }

    /// Unpacks a bit more. What was fresh before may be gone then.
    fn go_on(&mut self, reader: &mut (impl Read + Seek), lies: Lies) -> io::Result<()> {
        if self.used == self.input.len() && self.at.taken < lies.packed {
            lies.seek(reader, self.at.taken)?;
            let left = lies.packed - self.at.taken;
            self.input.clear();
            self.used = 0;
            let mut more = reader.by_ref().take(left.min(INPUT as u64));
            more.read_to_end(&mut self.input)?;
            if self.input.is_empty() {
                return Err(ErrorKind::UnexpectedEof.into());
            }
        }
        let input = self.input.get(self.used..).unwrap_or_default();
        let is_last = self.at.taken + input.len() as u64 >= lies.packed;
        let flags = if is_last {
            0
        } else {
            TINFL_FLAG_HAS_MORE_INPUT
        };
        let place = self.place(self.at.unpacked);
        let (status, used, made) =
            decompress(&mut self.at.state, input, &mut self.at.window, place, flags);
        self.used += used;
        self.at.taken += used as u64;
        self.at.unpacked += made as u64;
        self.fresh = made;
        self.is_over = status == TINFLStatus::Done;
        let goes_on = matches!(
            status,
            TINFLStatus::HasMoreOutput | TINFLStatus::NeedsMoreInput
        );
        if !self.is_over && !(goes_on && used + made > 0) {
            return Err(damaged());
        }
        // Whoever says less than it is hides how much there is to unpack.
        match self.at.unpacked > lies.size {
            true => Err(damaged()),
            false => Ok(()),
        }
    }

    /// Where a byte is in the window.
    fn place(&self, at: u64) -> usize {
        usize::try_from(at % WINDOW as u64).unwrap_or_default()
    }

    /// Copies fresh bytes from this place on.
    fn give(&self, at: u64, to: &mut [u8]) -> usize {
        let from = self.place(at);
        let count = usize::try_from(self.at.unpacked - at).unwrap_or_default();
        let fresh = self.at.window.get(from..WINDOW.min(from + count));
        let fresh = fresh.unwrap_or_default();
        let pairs = to.iter_mut().zip(fresh);
        pairs.map(|(to, from)| *to = *from).count()
    }
}

impl Inflated {
    fn read(
        &mut self,
        reader: &mut (impl Read + Seek),
        at: u64,
        to: &mut [u8],
    ) -> io::Result<usize> {
        if at >= self.lies.size || to.is_empty() {
            return Ok(0);
        }
        let after = self.marks.partition_point(|mark| mark.unpacked <= at);
        let mark = after.checked_sub(1).and_then(|mark| self.marks.get(mark));
        let begins = self.now.begins();
        if begins > at || mark.is_some_and(|mark| mark.unpacked > self.now.at.unpacked) {
            self.now = mark.map_or_else(Running::default, Running::from);
        }
        while self.now.at.unpacked <= at {
            if self.now.is_over {
                return Err(damaged());
            }
            self.now.go_on(reader, self.lies)?;
            let last = self.marks.last().map_or(0, |mark| mark.unpacked);
            if self.now.at.unpacked >= last + self.apart {
                self.marks.push(self.now.at.clone());
            }
        }
        Ok(self.now.give(at, to))
    }
}

/// The archive that is in a part, to be read as any other.
#[derive(Debug)]
pub(super) struct PartReader<'a, R> {
    pub(super) reader: &'a mut R,
    pub(super) part: &'a mut Part,
    at: u64,
}

impl<'a, R> PartReader<'a, R> {
    pub(super) fn new(reader: &'a mut R, part: &'a mut Part) -> Self {
        Self {
            reader,
            part,
            at: 0,
        }
    }
}

impl<R: Read + Seek> Read for PartReader<'_, R> {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        let count = match &mut *self.part {
            Part::Whole => return self.reader.read(to),
            Part::Stored(lies) => {
                let left = lies.size.saturating_sub(self.at);
                if left == 0 {
                    return Ok(0);
                }
                lies.seek(self.reader, self.at)?;
                self.reader.by_ref().take(left).read(to)?
            }
            Part::Deflated(inflated) => inflated.read(self.reader, self.at, to)?,
        };
        self.at += count as u64;
        Ok(count)
    }
}

impl<R: Seek> Seek for PartReader<'_, R> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let size = match &*self.part {
            Part::Whole => return self.reader.seek(to),
            Part::Stored(lies) => lies.size,
            Part::Deflated(inflated) => inflated.lies.size,
        };
        let at = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(by) => size.checked_add_signed(by),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
        };
        self.at = at.ok_or(ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write as _};

    use flate2::Compression;
    use flate2::write::DeflateEncoder;

    use super::*;

    /// Text that packs well, and some that does not.
    fn content(bytes: usize) -> Vec<u8> {
        let mut state = 7_u32;
        let mut next = || {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            state.to_be_bytes()[1]
        };
        (0..bytes)
            .map(|at| {
                if at / 5_000 % 3 == 0 {
                    next()
                } else {
                    b'a' + next() % 4
                }
            })
            .collect()
    }

    #[test]
    fn a_packed_part_is_read_at_any_place() {
        let content = content(5 << 20);
        let mut packed = b"before".to_vec();
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&content).unwrap();
        packed.extend(encoder.finish().unwrap());
        let lies = Lies {
            at: 6,
            packed: packed.len() as u64 - 6,
            size: content.len() as u64,
        };
        packed.extend(b"behind");
        let mut archive = Cursor::new(packed);
        let mut part = Part::deflated(lies, lies.size);
        let mut reader = PartReader::new(&mut archive, &mut part);
        let mut all = Vec::new();
        reader.read_to_end(&mut all).unwrap();
        assert!(all == content);
        // Backwards and forwards, over the marks and between them.
        for at in [
            0,
            1,
            4_999_999,
            2 << 20,
            (2 << 20) + 40_000,
            40_000,
            39_999,
            5 << 20,
        ] {
            reader.seek(SeekFrom::Start(at)).unwrap();
            let mut piece = Vec::new();
            (&mut reader).take(70_000).read_to_end(&mut piece).unwrap();
            let from = usize::try_from(at).unwrap();
            let expected = &content[from..content.len().min(from + 70_000)];
            assert!(piece == expected, "{at}");
        }
        let Part::Deflated(inflated) = &part else {
            unreachable_part()
        };
        let marks = inflated.marks.len();
        assert!((4..=5).contains(&marks), "{marks}");
    }

    fn unreachable_part() -> ! {
        panic!("it is packed")
    }

    #[test]
    fn one_that_is_damaged_or_lies_is_an_error() {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(&[7; 100_000]).unwrap();
        let packed = encoder.finish().unwrap();
        let length = packed.len() as u64;
        let read = |packed: &[u8], lies| {
            let mut archive = Cursor::new(packed.to_vec());
            let mut part = Part::deflated(lies, lies.size);
            let mut all = Vec::new();
            PartReader::new(&mut archive, &mut part)
                .read_to_end(&mut all)
                .map(|_| all.len())
        };
        let lies = |packed, size| Lies {
            at: 0,
            packed,
            size,
        };
        assert_eq!(read(&packed, lies(length, 100_000)).unwrap(), 100_000);
        assert!(
            read(&packed, lies(length, 50_000)).is_err(),
            "there is more"
        );
        assert!(
            read(&packed, lies(length, 200_000)).is_err(),
            "there is less"
        );
        assert!(read(&packed, lies(length - 3, 100_000)).is_err(), "cut");
        assert!(read(&[0xFF; 50], lies(50, 100)).is_err());
    }

    /// A part can say that it is as long as a number can be, and what is in it that something lies there.
    #[test]
    fn no_place_is_too_far_to_be_an_error() {
        let lies = Lies {
            at: 30,
            packed: u64::MAX,
            size: u64::MAX,
        };
        for mut part in [Part::Stored(lies), Part::deflated(lies, lies.size)] {
            let mut archive = Cursor::new(vec![0xFF; 100]);
            let mut reader = PartReader::new(&mut archive, &mut part);
            reader.seek(SeekFrom::End(-10)).unwrap();
            assert!(reader.read(&mut [0; 4]).is_err());
        }
    }
}
