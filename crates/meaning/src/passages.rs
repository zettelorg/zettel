//! What is stored of a page.

use super::made_by::MadeBy;
use super::piece::{Kind, PieceHash};
use super::vector::{NUMBERS, PassageVector};

/// Of the format. What the passages are of stands beside it.
const FORMAT: u8 = 1;
const HEAD: usize = 2;
const HASH: usize = 16;
const ENTRY: usize = HASH + NUMBERS;
const SUM: usize = 4;

/// The numbers of a piece, or of a part of it, and the hash of all that the piece says.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage<K> {
    pub hash: PieceHash<K>,
    pub vector: PassageVector,
}

/// The passages of a page, in its order: those of its text, or those of its comments. Several in a row can have the same
/// hash: those of a piece that a model could not read at once.
#[derive(Debug, Clone, PartialEq)]
pub struct Passages<K>(pub Vec<Passage<K>>);

impl<K> Passages<K> {
    /// What a page takes in memory of which there are no passages, with its place in a list, in bytes.
    pub const NONE: usize = 128;

    /// What these take in memory, with their place in a list, in bytes. Whoever keeps the passages of many pages and whoever
    /// says how many pages are compared count by this, both.
    #[must_use]
    pub fn memory(&self) -> usize {
        let passages = self.0.len() * size_of::<Passage<K>>();
        Self::NONE + if passages == 0 { 0 } else { 64 + passages }
    }
}

impl<K> Default for Passages<K> {
    fn default() -> Self {
        Self(Vec::new())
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

/// Passages from another place, with what they were made by. They are of use only for whoever makes them the same way, so
/// there is no other way to them than to say what that is now.
#[derive(Debug, Clone, Copy)]
pub struct Stored<'a> {
    pub made_by: MadeBy,
    pub passages: &'a [u8],
}

impl Stored<'_> {
    /// Nothing if they were made by another model than `now`, or cut in another way.
    ///
    /// # Errors
    ///
    /// Fails if [`Passages::to_stored`] never gave this, for passages of this kind.
    pub fn read<K: Kind>(self, now: MadeBy) -> Result<Option<Passages<K>>, Damaged> {
        if self.made_by == now {
            Passages::from_stored(self.passages).map(Some)
        } else {
            Ok(None)
        }
    }

    /// Whether they can be read, whoever made them.
    ///
    /// # Errors
    ///
    /// Fails if they cannot.
    pub fn inspect<K: Kind>(self) -> Result<(), Damaged> {
        Passages::<K>::from_stored(self.passages).map(drop)
    }
}

impl<K: Kind> Passages<K> {
    /// The numbers of a piece that says this, if they are there: then nobody has to compute them again.
    pub fn vectors(&self, hash: PieceHash<K>) -> impl Iterator<Item = &PassageVector> {
        let found = self.0.iter().filter(move |passage| passage.hash == hash);
        found.map(|passage| &passage.vector)
    }

    /// 400 bytes for each, and 6 more. No text is in there, but see the notes about [numbers](crate#numbers).
    #[must_use]
    pub fn to_stored(&self) -> Vec<u8> {
        let mut stored = Vec::with_capacity(HEAD + self.0.len() * ENTRY + SUM);
        stored.extend([FORMAT, K::STORED]);
        for passage in &self.0 {
            stored.extend(passage.hash.stored());
            stored.extend(passage.vector.stored());
        }
        stored.extend(crc32fast::hash(&stored).to_le_bytes());
        stored
    }

    fn from_stored(stored: &[u8]) -> Result<Self, Damaged> {
        let (head, _) = stored.split_first_chunk::<HEAD>().ok_or(Damaged::Length)?;
        if *head != [FORMAT, K::STORED] {
            return Err(Damaged::Format);
        }
        let (content, sum) = stored.split_last_chunk::<SUM>().ok_or(Damaged::Length)?;
        let (_, entries) = content.split_first_chunk::<HEAD>().ok_or(Damaged::Length)?;
        let (entries, rest) = entries.as_chunks::<ENTRY>();
        if !rest.is_empty() {
            return Err(Damaged::Length);
        }
        if crc32fast::hash(content) != u32::from_le_bytes(*sum) {
            return Err(Damaged::Checksum);
        }
        let passages = entries.iter().map(passage).collect::<Option<_>>();
        passages.map(Self).ok_or(Damaged::Numbers)
    }
}

fn passage<K: Kind>(entry: &[u8; ENTRY]) -> Option<Passage<K>> {
    let (hash, numbers) = entry.split_first_chunk::<HASH>()?;
    Some(Passage {
        hash: PieceHash::from_stored(*hash),
        vector: PassageVector::from_stored(numbers.try_into().ok()?)?,
    })
}
