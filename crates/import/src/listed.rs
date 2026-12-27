//! Lists for a report, which stay readable, and small, however bad the input is.

/// The first items of a list, and how many more there were.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed<T> {
    /// The items that were kept, in order.
    pub items: Vec<T>,
    /// How many further items were left out. Zero unless the input is unreasonable.
    pub omitted: usize,
}

impl<T> Default for Listed<T> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            omitted: 0,
        }
    }
}

impl<T> Listed<T> {
    /// Adds an item, or only counts it if there are `limit` already.
    pub(crate) fn push(&mut self, item: T, limit: usize) {
        if self.items.len() < limit {
            self.items.push(item);
        } else {
            self.omitted += 1;
        }
    }

    /// Adds an item whatever the length of the list, for what must not be left out.
    pub(crate) fn keep(&mut self, item: T) {
        self.items.push(item);
    }

    /// How many items there were, kept or not.
    #[must_use]
    pub fn total(&self) -> usize {
        self.items.len() + self.omitted
    }

    /// Whether there were no items.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.total() == 0
    }
}
