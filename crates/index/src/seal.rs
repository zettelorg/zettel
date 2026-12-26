//! What stands at the end of every file: which one it is, and a checksum for each part of it.
//!
//! Tantivy ends a file with a checksum of its own, but of all of it, so nobody can afford to look at it
//! while searching, and it does not say which file this is: with two files swapped an index opens, and
//! gives wrong answers. So this stands behind it, and Tantivy never sees it:
//!
//! | Bytes          | What                                        |
//! | -------------- | ------------------------------------------- |
//! | 4 for each part | the checksum of each [`PART`] bytes        |
//! | 8              | the length of what comes before all this    |
//! | any            | the name of the file                        |
//! | 4              | the length of the name                      |
//! | 4              | the checksum of the above, the [`Seal`]     |

use std::io::{self, Write};
use std::ops::Range;

use tantivy::directory::{AntiCallToken, TerminatingWrite, WritePtr};

/// How much is read and checked together.
pub(crate) const PART: usize = 16 * 1024;

/// Tells a file from every other, and from the same one with other content.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct Seal(u32);

/// The end of a file, read and found to be whole.
#[derive(Debug)]
pub(crate) struct Parts {
    /// What Tantivy wrote.
    pub(crate) length: usize,
    checksums: Box<[u32]>,
    pub(crate) seal: Seal,
}

/// Why a file is not what was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub(crate) enum NotWhole {
    #[error("the end of the file is damaged")]
    End,
    #[error("it is another file")]
    OtherFile,
    #[error("a part of the file is damaged")]
    Part,
    #[error("the file is not there any more")]
    Gone,
}

impl From<NotWhole> for io::Error {
    fn from(error: NotWhole) -> Self {
        Self::new(io::ErrorKind::InvalidData, error)
    }
}

impl Parts {
    /// Reads the end of the file `name`, which has `size` bytes, with `read`.
    pub(crate) fn read(
        name: &str,
        size: usize,
        read: impl Fn(Range<usize>) -> io::Result<Vec<u8>>,
    ) -> io::Result<Self> {
        let before = |end: usize, count: usize| end.checked_sub(count).ok_or(NotWhole::End);
        let after_name = before(size, 8)?;
        let last = read(after_name..size)?;
        let (name_length, seal) = last.split_at(4);
        let (name_length, seal) = (number(name_length)?, number(seal)?);
        let name_length = usize::try_from(name_length).map_err(|_error| NotWhole::End)?;
        let after_length = before(after_name, name_length)?;
        let after_checksums = before(after_length, 8)?;
        let length = read(after_checksums..after_length)?;
        let length = <[u8; 8]>::try_from(length.as_slice()).map_err(|_error| NotWhole::End)?;
        let length = usize::try_from(u64::from_le_bytes(length)).map_err(|_error| NotWhole::End)?;
        if length > after_checksums || after_checksums - length != length.div_ceil(PART) * 4 {
            return Err(NotWhole::End.into());
        }
        let end = read(length..size - 4)?;
        if crc32fast::hash(&end) != seal {
            return Err(NotWhole::End.into());
        }
        let own_name = end.get(after_length - length..after_name - length);
        if own_name != Some(name.as_bytes()) {
            return Err(NotWhole::OtherFile.into());
        }
        let checksums = end.get(..after_checksums - length).unwrap_or_default();
        let (checksums, _) = checksums.as_chunks();
        let checksums = checksums.iter().map(|bytes| u32::from_le_bytes(*bytes));
        Ok(Self {
            length,
            checksums: checksums.collect(),
            seal: Seal(seal),
        })
    }

    /// Whether `bytes` are what was written there. They begin with part number `first` and end with a part.
    pub(crate) fn check(&self, first: usize, bytes: &[u8]) -> Result<(), NotWhole> {
        let checksums = self.checksums.get(first..).unwrap_or_default();
        let mut parts = bytes.chunks(PART).zip(checksums);
        let count = bytes.len().div_ceil(PART).min(checksums.len());
        let is_whole = count == bytes.len().div_ceil(PART)
            && parts.all(|(part, checksum)| crc32fast::hash(part) == *checksum);
        is_whole.then_some(()).ok_or(NotWhole::Part)
    }
}

fn number(bytes: &[u8]) -> Result<u32, NotWhole> {
    let bytes = <[u8; 4]>::try_from(bytes).map_err(|_error| NotWhole::End)?;
    Ok(u32::from_le_bytes(bytes))
}

/// Writes a file and its end.
pub(crate) struct Sealing<F> {
    file: WritePtr,
    name: String,
    length: u64,
    checksums: Vec<u8>,
    /// The checksum of the part that is being written, and how much of it there is.
    part: (crc32fast::Hasher, usize),
    /// Gets the seal when the file is complete.
    sealed: F,
}

impl<F: FnMut(Seal)> Sealing<F> {
    pub(crate) fn new(file: WritePtr, name: String, sealed: F) -> Self {
        Self {
            file,
            name,
            length: 0,
            checksums: Vec::new(),
            part: (crc32fast::Hasher::new(), 0),
            sealed,
        }
    }

    fn end_part(&mut self) {
        let (part, length) = std::mem::take(&mut self.part);
        if length > 0 {
            self.checksums.extend(part.finalize().to_le_bytes());
        }
    }
}

impl<F: FnMut(Seal)> Write for Sealing<F> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let room = PART - self.part.1;
        let bytes = bytes.get(..room).unwrap_or(bytes);
        let written = self.file.write(bytes)?;
        self.part.0.update(bytes.get(..written).unwrap_or(bytes));
        self.part.1 += written;
        self.length += u64::try_from(written).unwrap_or_default();
        if self.part.1 == PART {
            self.end_part();
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}

impl<F: FnMut(Seal)> TerminatingWrite for Sealing<F> {
    fn terminate_ref(&mut self, token: AntiCallToken) -> io::Result<()> {
        self.end_part();
        let mut end = std::mem::take(&mut self.checksums);
        end.extend(self.length.to_le_bytes());
        end.extend(self.name.as_bytes());
        let name_length = u32::try_from(self.name.len()).unwrap_or(u32::MAX);
        end.extend(name_length.to_le_bytes());
        let seal = crc32fast::hash(&end);
        self.file.write_all(&end)?;
        self.file.write_all(&seal.to_le_bytes())?;
        self.file.terminate_ref(token)?;
        (self.sealed)(Seal(seal));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use tantivy::Directory as _;
    use tantivy::directory::RamDirectory;

    use super::*;

    fn written(name: &str, content: &[u8]) -> Vec<u8> {
        let folder = RamDirectory::create();
        let path = std::path::Path::new("file");
        let mut seal = None;
        let mut file = Sealing::new(
            folder.open_write(path).unwrap(),
            name.to_owned(),
            |sealed| {
                seal = Some(sealed);
            },
        );
        file.write_all(content).unwrap();
        file.terminate().unwrap();
        assert!(seal.is_some());
        folder
            .open_read(path)
            .unwrap()
            .read_bytes()
            .unwrap()
            .to_vec()
    }

    fn read(name: &str, file: &[u8]) -> io::Result<Parts> {
        Parts::read(name, file.len(), |range| Ok(file[range].to_vec()))
    }

    #[test]
    fn a_file_is_what_was_written_and_says_which_one_it_is() {
        for length in [0, 1, PART - 1, PART, PART + 1, 3 * PART + 7] {
            let content: Vec<u8> = (0..length)
                .map(|at| u8::try_from(at % 251).unwrap())
                .collect();
            let file = written("a.idx", &content);
            let parts = read("a.idx", &file).unwrap();
            assert_eq!(parts.length, length);
            assert_eq!(parts.check(0, &content), Ok(()));
            assert!(read("b.idx", &file).is_err());
            if length > PART {
                assert_eq!(parts.check(1, &content[PART..]), Ok(()));
                assert_eq!(parts.check(0, &content[PART..]), Err(NotWhole::Part));
                let mut other = content.clone();
                other[PART] ^= 1;
                assert_eq!(parts.check(0, &other), Err(NotWhole::Part));
            }
            // More than there was is not what was written either.
            assert_eq!(
                parts.check(0, &[&content[..], &[0; PART]].concat()),
                Err(NotWhole::Part)
            );
        }
    }

    #[test]
    fn every_byte_of_the_end_counts() {
        let file = written("a.idx", &[7; 100]);
        for at in 100..file.len() {
            let mut other = file.clone();
            other[at] ^= 4;
            assert!(read("a.idx", &other).is_err(), "{at}");
        }
        for length in 0..file.len() {
            assert!(read("a.idx", &file[..length]).is_err(), "{length}");
        }
        assert!(read("a.idx", &[&file[..], &[0]].concat()).is_err());
    }
}
