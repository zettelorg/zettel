//! Keeps the size of the encoded document known without encoding it for every keystroke.

/// More bytes than one change can add on top of its own. Inserting into or deleting from the
/// middle of a struct splits it, up to twice, and each part then has a header of its own: a byte,
/// two references of two numbers, and a length, with numbers of eight bytes at most.
const PER_CHANGE: usize = 2 * 48;

/// An upper bound of the encoded size. It runs ahead of the real size, and only when it reaches
/// the maximum is the document measured.
#[derive(Debug)]
pub(super) struct SizeBudget {
    max: usize,
    bound: usize,
}

impl SizeBudget {
    pub(super) fn new(max: usize) -> Self {
        // Unknown, so that the first question measures.
        Self {
            max,
            bound: usize::MAX,
        }
    }

    /// Whether the document has room for `bytes` more.
    pub(super) fn has_room<E>(
        &mut self,
        bytes: usize,
        measure: impl FnOnce() -> Result<usize, E>,
    ) -> Result<bool, E> {
        if self.bound.saturating_add(bytes) > self.max {
            self.bound = measure()?;
        }
        Ok(self.bound.saturating_add(bytes) <= self.max)
    }

    /// Whether the document is still of a size that can be kept. It may be somewhat above the
    /// maximum: deleting from a full document adds a few bytes at first, and has to be possible.
    pub(super) fn is_bearable<E>(
        &mut self,
        measure: impl FnOnce() -> Result<usize, E>,
    ) -> Result<bool, E> {
        let bearable = self.max.saturating_add(self.max / 8);
        if self.bound > bearable {
            self.bound = measure()?;
        }
        Ok(self.bound <= bearable)
    }

    /// Counts an update that has been applied: its bytes, and its structs and deleted ranges.
    pub(super) fn grow(&mut self, bytes: usize, changes: usize) {
        let overhead = changes.saturating_mul(PER_CHANGE);
        self.bound = self.bound.saturating_add(bytes).saturating_add(overhead);
    }
}

#[cfg(test)]
mod tests {
    use std::convert::Infallible;

    use super::SizeBudget;

    fn measured(size: usize) -> impl FnOnce() -> Result<usize, Infallible> {
        move || Ok(size)
    }

    fn unmeasured() -> Result<usize, Infallible> {
        panic!("there is room without measuring")
    }

    #[test]
    fn it_measures_only_near_the_maximum() {
        let mut budget = SizeBudget::new(10_000);
        assert_eq!(budget.has_room(0, measured(1_000)), Ok(true));
        for _ in 0..50 {
            budget.grow(10, 1);
            assert_eq!(budget.has_room(10, unmeasured), Ok(true));
        }
        budget.grow(10, 100);
        assert_eq!(budget.has_room(10, measured(9_990)), Ok(true));
        assert_eq!(budget.has_room(11, measured(9_990)), Ok(false));

        budget.grow(1_000, 0);
        assert_eq!(budget.is_bearable(unmeasured), Ok(true));
        budget.grow(1_000, 0);
        assert_eq!(budget.is_bearable(measured(11_250)), Ok(true));
        budget.grow(1, 0);
        assert_eq!(budget.is_bearable(measured(11_251)), Ok(false));
    }
}
