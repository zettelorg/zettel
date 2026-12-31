//! Some of the terms of a query.

use crate::constants::TERMS;

/// Terms by their place in [`Terms::terms`](crate::Terms). There is one bit for each that a query can have.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TermSet(u16);

const _: () = assert!(TERMS <= 16, "a set has a bit for each term");

impl TermSet {
    pub const NONE: Self = Self(0);
    pub const ALL: Self = Self(u16::MAX);

    const fn bit(term: usize) -> u16 {
        if term < TERMS { 1 << term } else { 0 }
    }

    pub const fn insert(&mut self, term: usize) {
        self.0 |= Self::bit(term);
    }

    #[must_use]
    pub const fn has(self, term: usize) -> bool {
        self.0 & Self::bit(term) != 0
    }

    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    /// Those that are in both.
    #[must_use]
    pub const fn among(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }

    #[must_use]
    pub const fn without(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }

    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    #[must_use]
    pub const fn len(self) -> u32 {
        self.0.count_ones()
    }
}
