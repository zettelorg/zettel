//! By what the numbers of a page were made.

use std::fmt;

use sha2::{Digest as _, Sha256};

use super::CUT_VERSION;

/// How many numbers a model gives for a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Size(u16);

impl Size {
    /// Of the model that comes with the server.
    pub const BUILT_IN: Self = Self(384);
    /// No model that people use gives more. The more there are, the fewer pages fit into the memory.
    pub const MOST: u16 = 4_096;
    const LEAST: u16 = 32;

    /// `None` for what no model has.
    #[must_use]
    pub fn new(numbers: usize) -> Option<Self> {
        let numbers = u16::try_from(numbers).ok()?;
        (Self::LEAST..=Self::MOST)
            .contains(&numbers)
            .then_some(Self(numbers))
    }

    #[must_use]
    pub fn numbers(self) -> usize {
        usize::from(self.0)
    }

    pub(crate) fn stored(self) -> [u8; 2] {
        self.0.to_le_bytes()
    }

    pub(crate) fn from_stored(stored: [u8; 2]) -> Option<Self> {
        Self::new(u16::from_le_bytes(stored).into())
    }
}

/// Stands for the model, how it is asked and how pages are cut, and says how many numbers it gives. Vectors of two of these say
/// nothing about each other: whatever was made by another one than today's counts as not there, and nothing compares the two.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct MadeBy {
    mark: [u8; 16],
    size: Size,
}

impl MadeBy {
    /// Of a model, by all that says what its numbers are. [`CUT_VERSION`] is always in it, and the size unless that is the one
    /// of the model that comes with the server.
    #[must_use]
    pub fn model(size: Size, parts: &[&str]) -> Self {
        Self::with_version(CUT_VERSION, size, parts)
    }

    fn with_version(version: u16, size: Size, parts: &[&str]) -> Self {
        let mut hash = Sha256::new();
        hash.update(version.to_le_bytes());
        for part in parts {
            // By itself, so that no two lists of parts give the same.
            hash.update(Sha256::digest(part));
        }
        if size != Size::BUILT_IN {
            hash.update(size.stored());
        }
        let hash: [u8; 32] = hash.finalize().into();
        Self {
            mark: std::array::from_fn(|at| hash[at]),
            size,
        }
    }

    #[must_use]
    pub fn size(self) -> Size {
        self.size
    }

    /// What is stored beside the numbers. It says which size they have only to whoever knows the model.
    #[must_use]
    pub fn to_stored(self) -> [u8; 16] {
        self.mark
    }
}

impl fmt::Debug for MadeBy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:032x}", u128::from_be_bytes(self.mark))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whatever_changes_the_numbers_changes_it() {
        let of = |version, size, parts: &[&str]| {
            MadeBy::with_version(version, Size::new(size).unwrap(), parts)
        };
        let now = of(1, 384, &["model", "file"]);
        assert_eq!(now, of(1, 384, &["model", "file"]));
        let others = [
            of(2, 384, &["model", "file"]),
            of(1, 768, &["model", "file"]),
            of(1, 1024, &["model", "file"]),
            of(1, 384, &["model", "file2"]),
            of(1, 384, &["modelfile"]),
            of(1, 384, &["mode", "lfile"]),
            of(1, 384, &["file", "model"]),
        ];
        let marks: std::collections::HashSet<_> = others.iter().map(|it| it.to_stored()).collect();
        assert_eq!(marks.len(), others.len());
        assert!(others.iter().all(|other| *other != now));
        assert!(!marks.contains(&now.to_stored()));
    }

    /// The pages that a server before this one has read need not be read again.
    #[test]
    fn what_is_stored_of_the_model_that_comes_with_the_server_stays() {
        let now = MadeBy::with_version(1, Size::BUILT_IN, &["model", "file"]);
        assert_eq!(format!("{now:?}"), "7c76e53e4b8859f7e67b83dbeee1d05e");
    }

    #[test]
    fn a_size_is_one_that_a_model_can_have() {
        for (numbers, is_one) in [
            (0, false),
            (31, false),
            (32, true),
            (4_096, true),
            (4_097, false),
            (70_000, false),
        ] {
            assert_eq!(Size::new(numbers).is_some(), is_one, "{numbers}");
        }
    }
}
