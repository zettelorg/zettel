//! What is stored of a page.

use super::piece::PieceHash;
use super::vector::{NUMBERS, PassageVector};

/// Stands in front, and changes with the format.
const FORMAT: u8 = 1;
const HASH: usize = 16;
const ENTRY: usize = HASH + NUMBERS;
const SUM: usize = 4;

/// A piece, by what it says, and its numbers.
#[derive(Debug, Clone, PartialEq)]
pub struct Passage {
    pub hash: PieceHash,
    pub vector: PassageVector,
}

/// The passages of a page, in its order: those of its text, or those of its comments, and never both.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Passages(pub Vec<Passage>);

/// What was stored is not what was written. The page is read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Damaged {
    #[error("the passages are in a format that is not known")]
    Format,
    #[error("the passages are cut off")]
    Length,
    #[error("the passages do not fit their checksum")]
    Checksum,
    #[error("the passages have numbers that are never written")]
    Numbers,
}

impl Passages {
    /// The numbers of a piece that says this, if they are there: then nobody has to compute them again.
    #[must_use]
    pub fn vector(&self, hash: PieceHash) -> Option<&PassageVector> {
        let found = self.0.iter().find(|passage| passage.hash == hash);
        found.map(|passage| &passage.vector)
    }

    /// 400 bytes for each, and 5 more. No text is in there, but see the notes about [numbers](crate#numbers).
    #[must_use]
    pub fn to_stored(&self) -> Vec<u8> {
        let mut stored = Vec::with_capacity(1 + self.0.len() * ENTRY + SUM);
        stored.push(FORMAT);
        for passage in &self.0 {
            stored.extend(passage.hash.0);
            stored.extend(passage.vector.stored());
        }
        stored.extend(crc32fast::hash(&stored).to_le_bytes());
        stored
    }

    /// # Errors
    ///
    /// Fails if [`Self::to_stored`] never gave this.
    pub fn from_stored(stored: &[u8]) -> Result<Self, Damaged> {
        let (format, _) = stored.split_first().ok_or(Damaged::Length)?;
        if *format != FORMAT {
            return Err(Damaged::Format);
        }
        let (content, sum) = stored.split_last_chunk::<SUM>().ok_or(Damaged::Length)?;
        let (_, entries) = content.split_first().ok_or(Damaged::Length)?;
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

fn passage(entry: &[u8; ENTRY]) -> Option<Passage> {
    let (hash, numbers) = entry.split_first_chunk::<HASH>()?;
    Some(Passage {
        hash: PieceHash(*hash),
        vector: PassageVector::from_stored(numbers.try_into().ok()?)?,
    })
}
