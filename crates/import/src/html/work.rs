//! A budget on how much work one note may cause.
//!
//! The parser can repeat an element, with all its attributes, in every later paragraph, and some
//! elements look at everything below them. So a small note can ask for a great deal of work in more
//! ways than can be listed. Everything whose cost depends on the input is therefore charged here,
//! and a note that spends too much is converted by the text-only fallback instead.

use std::cell::Cell;

/// Allowed to every note, however short.
const BASE: usize = 1024 * 1024;

/// What is left of a budget. A unit is about the work of looking at one byte.
#[derive(Debug)]
pub(super) struct Work(Cell<Option<usize>>);

impl Work {
    /// A budget in proportion to the size of the markup.
    pub(super) fn for_markup(bytes: usize, units_per_byte: usize) -> Self {
        let units = bytes.saturating_mul(units_per_byte).saturating_add(BASE);
        Self(Cell::new(Some(units)))
    }

    pub(super) fn charge(&self, units: usize) {
        self.0
            .set(self.0.get().and_then(|left| left.checked_sub(units)));
    }

    #[cfg(test)]
    pub(super) fn left(&self) -> usize {
        self.0.get().unwrap_or(0)
    }

    pub(super) fn is_exceeded(&self) -> bool {
        self.0.get().is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_budget_stays_exceeded() {
        let work = Work::for_markup(10, 3);
        work.charge(BASE + 30);
        assert!(!work.is_exceeded());
        work.charge(1);
        assert!(work.is_exceeded());
        work.charge(0);
        assert!(work.is_exceeded());
    }
}
