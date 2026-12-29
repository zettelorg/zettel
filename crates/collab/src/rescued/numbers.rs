//! The numbers that a text is looked for with. Each kind is a type of its own, so that the compiler says
//! when one is taken for another.

use std::ops::{Add, Range};

/// Where a letter is among those that an update adds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct At(pub(super) usize);

impl Add<usize> for At {
    type Output = Self;

    /// So many letters further on.
    fn add(self, letters: usize) -> Self {
        Self(self.0.saturating_add(letters))
    }
}

/// Letters that an update adds one after the other.
pub(super) trait Run {
    /// How many they are.
    fn letters(&self) -> usize;
    /// Where they are in a list of all that the update adds.
    fn places(&self) -> Range<usize>;
}

impl Run for Range<At> {
    fn letters(&self) -> usize {
        self.end.0.saturating_sub(self.start.0)
    }

    fn places(&self) -> Range<usize> {
        self.start.0..self.end.0
    }
}

/// The number of a letter in a text: so many letters of the text read before it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct InText(pub(super) usize);

/// The number of a text among those of a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct TextNo(pub(super) usize);

/// The number of a shape among those of a claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct ShapeNo(pub(super) usize);

/// The work that a claim may still be: a step is about as long as it takes to compare one letter. Work is
/// paid for before it is done, and there is no other way to take a step: what was done is never more than
/// the steps that there were.
#[derive(Debug)]
pub(super) struct Steps {
    all: usize,
    left: usize,
}

impl Steps {
    pub(super) fn of(steps: usize) -> Self {
        Self {
            all: steps,
            left: steps,
        }
    }

    /// Takes the steps for some work. `None` when fewer are left: then that work is not to be done, nor
    /// any after it, and no step is left.
    #[must_use]
    pub(super) fn pay(&mut self, work: usize) -> Option<()> {
        let left = self.left.checked_sub(work);
        self.left = left.unwrap_or(0);
        left.map(|_| ())
    }

    pub(super) fn are_left(&self) -> bool {
        self.left > 0
    }

    /// How many were taken.
    pub(super) fn used(&self) -> usize {
        self.all - self.left
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn work_is_paid_for_with_the_steps_that_are_left() {
        let mut steps = Steps::of(10);
        assert_eq!(steps.pay(4), Some(()));
        assert_eq!((steps.used(), steps.are_left()), (4, true));
        assert_eq!(steps.pay(6), Some(()));
        assert_eq!((steps.used(), steps.are_left()), (10, false));
        assert_eq!(steps.pay(1), None);
        assert_eq!(steps.used(), 10);
    }

    /// Smaller work that comes later is not done instead.
    #[test]
    fn work_that_the_steps_do_not_pay_for_ends_them() {
        let mut steps = Steps::of(10);
        assert_eq!(steps.pay(4), Some(()));
        assert_eq!(steps.pay(7), None);
        assert_eq!((steps.used(), steps.are_left()), (10, false));
        assert_eq!(steps.pay(1), None);
    }

    #[test]
    fn letters_one_after_the_other_are_counted_from_where_they_begin() {
        let run = At(3)..At(3) + 4;
        assert_eq!((run.letters(), run.places()), (4, 3..7));
        assert_eq!((At(5)..At(3)).letters(), 0);
    }
}
