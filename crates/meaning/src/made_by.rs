//! By what the numbers of a page were made.

use std::fmt;

use sha2::{Digest as _, Sha256};

use super::CUT_VERSION;

/// Stands for the model, how its files are read and how pages are cut. Vectors of two of these say nothing about each
/// other: whatever was made by another one than today's counts as not there.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MadeBy([u8; 16]);

impl MadeBy {
    /// Of a model, by all that says what its numbers are. [`CUT_VERSION`] is always in it.
    #[must_use]
    pub fn model(parts: &[&str]) -> Self {
        Self::with_version(CUT_VERSION, parts)
    }

    fn with_version(version: u16, parts: &[&str]) -> Self {
        let mut hash = Sha256::new();
        hash.update(version.to_le_bytes());
        for part in parts {
            // By itself, so that no two lists of parts give the same.
            hash.update(Sha256::digest(part));
        }
        let hash: [u8; 32] = hash.finalize().into();
        Self(std::array::from_fn(|at| hash[at]))
    }

    #[must_use]
    pub fn to_stored(self) -> [u8; 16] {
        self.0
    }

    #[must_use]
    pub fn from_stored(stored: [u8; 16]) -> Self {
        Self(stored)
    }
}

impl fmt::Debug for MadeBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", u128::from_be_bytes(self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_changes_the_numbers_changes_it() {
        let now = MadeBy::with_version(1, &["model", "file"]);
        assert_eq!(now, MadeBy::with_version(1, &["model", "file"]));
        assert_eq!(MadeBy::from_stored(now.to_stored()), now);
        let others = [
            MadeBy::with_version(2, &["model", "file"]),
            MadeBy::with_version(1, &["model", "file2"]),
            MadeBy::with_version(1, &["modelfile"]),
            MadeBy::with_version(1, &["mode", "lfile"]),
            MadeBy::with_version(1, &["file", "model"]),
        ];
        for other in others {
            assert_ne!(other, now);
        }
    }
}
