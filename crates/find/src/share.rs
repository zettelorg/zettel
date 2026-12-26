//! A number between nothing and everything.

/// A share, from 0 to 1.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Share(f64);

impl Share {
    pub const NONE: Self = Self(0.0);
    pub const ALL: Self = Self(1.0);

    /// `value`, brought into the range from 0 to 1. What is not a number is nothing.
    #[must_use]
    pub const fn new(value: f64) -> Self {
        if value > 0.0 {
            Self(value.min(1.0))
        } else {
            Self::NONE
        }
    }

    /// How much `part` is of `whole`. Nothing is no part of nothing.
    #[must_use]
    pub fn of(part: usize, whole: usize) -> Self {
        if whole == 0 {
            return Self::NONE;
        }
        Self::new(real(part) / real(whole))
    }

    #[must_use]
    pub const fn get(self) -> f64 {
        self.0
    }

    /// A share of this share.
    #[must_use]
    pub fn times(self, other: Self) -> Self {
        Self::new(self.0 * other.0)
    }

    #[must_use]
    pub fn max(self, other: Self) -> Self {
        Self(self.0.max(other.0))
    }

    #[must_use]
    pub fn is_none(self) -> bool {
        self.0 <= 0.0
    }
}

/// A count as a number to calculate with. Nothing here counts beyond four billion.
pub(crate) fn real(count: usize) -> f64 {
    u32::try_from(count).map_or(f64::from(u32::MAX), f64::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_stays_in_its_range() {
        for (value, share) in [(-1.0, 0.0), (0.3, 0.3), (7.0, 1.0), (f64::NAN, 0.0)] {
            assert_eq!(Share::new(value).get(), share);
        }
        assert_eq!(Share::of(1, 4).get(), 0.25);
        assert_eq!(Share::of(0, 0), Share::NONE);
    }
}
