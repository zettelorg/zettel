//! What is stored of a page.

use std::fmt;

use super::made_by::{MadeBy, Size};
use super::piece::{Kind, PieceHash};
use super::vector::{PassageVector, length_of};

/// Of the format. What the passages are of stands beside it. In the first one there are as many numbers as the model gives that
/// comes with the server, and the second one says how many there are.
const FORMAT: u8 = 1;
const WITH_SIZE: u8 = 2;
const HEAD: usize = 2;
const HASH: usize = 16;
const SUM: usize = 4;

/// The passages of a page, in its order: those of its text, or those of its comments, all made by one model. Each has the
/// numbers of a piece, or of a part of it, and the hash of all that the piece says. Several in a row can have the same hash:
/// those of a piece that a model could not read at once.
#[derive(Clone, PartialEq)]
pub struct Passages<K> {
    made_by: MadeBy,
    hashes: Vec<PieceHash<K>>,
    lengths: Vec<f32>,
    /// As many for each as `made_by` says, one passage after the other.
    numbers: Vec<i8>,
}

/// It is made by another model than the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the numbers of two models do not go together")]
pub struct OfAnotherModel;

impl<K> Passages<K> {
    /// What a page takes in memory of which there are no passages, with its place in a list, in bytes.
    pub const NONE: usize = 192;

    /// Of a page that says nothing.
    #[must_use]
    pub fn none(made_by: MadeBy) -> Self {
        Self {
            made_by,
            hashes: Vec::new(),
            lengths: Vec::new(),
            numbers: Vec::new(),
        }
    }

    #[must_use]
    pub fn made_by(&self) -> MadeBy {
        self.made_by
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.hashes.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }

    /// What each of them is made of, in their order.
    pub fn hashes(&self) -> impl Iterator<Item = PieceHash<K>>
    where
        K: Copy,
    {
        self.hashes.iter().copied()
    }

    /// # Errors
    ///
    /// Fails for numbers of another model.
    pub fn push(
        &mut self,
        hash: PieceHash<K>,
        vector: &PassageVector,
    ) -> Result<(), OfAnotherModel> {
        if vector.made_by() != self.made_by {
            return Err(OfAnotherModel);
        }
        self.hashes.push(hash);
        self.lengths.push(vector.length());
        self.numbers.extend_from_slice(vector.numbers());
        Ok(())
    }

    /// What these take in memory, with their place in a list, in bytes. Whoever keeps the passages of many pages and whoever
    /// says how many pages are compared count by this, both.
    #[must_use]
    pub fn memory(&self) -> usize {
        Self::memory_of(self.len(), self.made_by.size())
    }

    /// The same of so many passages with so many numbers.
    #[must_use]
    pub fn memory_of(passages: usize, size: Size) -> usize {
        // Three blocks of memory, and what the allocator has beside each.
        let blocks = if passages == 0 { 0 } else { 3 * 16 };
        Self::NONE + blocks + passages * (HASH + size_of::<f32>() + size.numbers())
    }
}

impl<K: Copy> Passages<K> {
    pub(crate) fn parts(&self) -> impl Iterator<Item = (PieceHash<K>, &[i8], f32)> {
        let size = self.made_by.size().numbers();
        let hashes = self.hashes.iter().copied();
        let each = hashes
            .zip(self.numbers.chunks_exact(size))
            .zip(&self.lengths);
        each.map(|((hash, numbers), length)| (hash, numbers, *length))
    }
}

/// The numbers say what the page says, which is in no log.
impl<K> fmt::Debug for Passages<K> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Passages({} by {:?})", self.len(), self.made_by)
    }
}

/// What was stored is not what was written. The page is read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Damaged {
    #[error("the passages are in a format that is not known, or are of something else")]
    Format,
    #[error("the passages are cut off")]
    Length,
    #[error("the passages do not fit their checksum")]
    Checksum,
    #[error("the passages have numbers that are never written")]
    Numbers,
}

/// Passages from another place, with the mark of what they were made by ([`MadeBy::to_stored`]). They are of use only for
/// whoever makes them the same way, so there is no other way to them than to say what that is now.
#[derive(Debug, Clone, Copy)]
pub struct Stored<'a> {
    pub mark: [u8; 16],
    pub passages: &'a [u8],
}

impl Stored<'_> {
    /// Nothing if they were made by another model than `now`, or cut in another way.
    ///
    /// # Errors
    ///
    /// Fails if [`Passages::to_stored`] never gave this, for passages of this kind and this model.
    pub fn read<K: Kind>(self, now: MadeBy) -> Result<Option<Passages<K>>, Damaged> {
        if self.mark != now.to_stored() {
            return Ok(None);
        }
        let checked = Checked::of::<K>(self.passages)?;
        if checked.size != now.size() {
            return Err(Damaged::Numbers);
        }
        let mut passages = Passages {
            made_by: now,
            hashes: Vec::with_capacity(checked.count()),
            lengths: Vec::with_capacity(checked.count()),
            numbers: Vec::with_capacity(checked.count() * checked.size.numbers()),
        };
        for (hash, numbers, length) in checked.passages() {
            passages.hashes.push(PieceHash::from_stored(hash));
            passages.lengths.push(length.ok_or(Damaged::Numbers)?);
            passages
                .numbers
                .extend(numbers.iter().map(|it| it.cast_signed()));
        }
        Ok(Some(passages))
    }

    /// Whether they can be read, whoever made them.
    ///
    /// # Errors
    ///
    /// Fails if they cannot.
    pub fn inspect<K: Kind>(self) -> Result<(), Damaged> {
        let checked = Checked::of::<K>(self.passages)?;
        let are_right = checked.passages().all(|(.., length)| length.is_some());
        are_right.then_some(()).ok_or(Damaged::Numbers)
    }
}

/// What is stored, without its head and its sum, which are right.
struct Checked<'a> {
    size: Size,
    entries: &'a [u8],
}

impl<'a> Checked<'a> {
    fn of<K: Kind>(stored: &'a [u8]) -> Result<Self, Damaged> {
        let (head, _) = stored.split_first_chunk::<HEAD>().ok_or(Damaged::Length)?;
        let [format, kind] = *head;
        if kind != K::STORED || ![FORMAT, WITH_SIZE].contains(&format) {
            return Err(Damaged::Format);
        }
        let (content, sum) = stored.split_last_chunk::<SUM>().ok_or(Damaged::Length)?;
        let (_, entries) = content.split_first_chunk::<HEAD>().ok_or(Damaged::Length)?;
        let (size, entries) = if format == FORMAT {
            (Size::BUILT_IN, entries)
        } else {
            let (size, entries) = entries.split_first_chunk().ok_or(Damaged::Length)?;
            (Size::from_stored(*size).ok_or(Damaged::Format)?, entries)
        };
        if !entries.len().is_multiple_of(HASH + size.numbers()) {
            return Err(Damaged::Length);
        }
        if crc32fast::hash(content) != u32::from_le_bytes(*sum) {
            return Err(Damaged::Checksum);
        }
        Ok(Self { size, entries })
    }

    fn count(&self) -> usize {
        self.entries.len() / (HASH + self.size.numbers())
    }

    /// Each with its length, and without one if no vector has these numbers.
    fn passages(&self) -> impl Iterator<Item = ([u8; HASH], &'a [u8], Option<f32>)> {
        let entries = self.entries.chunks_exact(HASH + self.size.numbers());
        entries.filter_map(|entry| {
            let (hash, numbers) = entry.split_first_chunk::<HASH>()?;
            let length = length_of(numbers.iter().map(|it| it.cast_signed()));
            Some((*hash, numbers, length))
        })
    }
}

impl<K: Kind> Passages<K> {
    /// The numbers of a piece that says this, if they are there: then nobody has to compute them again.
    pub fn vectors(&self, hash: PieceHash<K>) -> impl Iterator<Item = PassageVector> {
        let found = self.parts().filter(move |(other, ..)| *other == hash);
        found.map(|(_, numbers, length)| PassageVector::again(self.made_by, numbers, length))
    }

    /// One byte for each number, 16 more for each passage, and a few for all. No text is in there, but see the notes about
    /// [numbers](crate#numbers).
    #[must_use]
    pub fn to_stored(&self) -> Vec<u8> {
        let size = self.made_by.size();
        let entries = self.len() * (HASH + size.numbers());
        let mut stored = Vec::with_capacity(HEAD + 2 + entries + SUM);
        if size == Size::BUILT_IN {
            stored.extend([FORMAT, K::STORED]);
        } else {
            stored.extend([WITH_SIZE, K::STORED]);
            stored.extend(size.stored());
        }
        for (hash, numbers, _) in self.parts() {
            stored.extend(hash.stored());
            stored.extend(numbers.iter().map(|it| it.cast_unsigned()));
        }
        stored.extend(crc32fast::hash(&stored).to_le_bytes());
        stored
    }
}
