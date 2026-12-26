//! The least of many, without keeping all.

/// The `most` least items.
#[derive(Debug)]
pub(crate) struct Top<T> {
    most: usize,
    items: Vec<T>,
    /// There are enough items up to this one.
    bound: Option<T>,
}

impl<T: Ord + Copy> Top<T> {
    pub(crate) fn new(most: usize) -> Self {
        Self {
            most,
            items: Vec::new(),
            bound: None,
        }
    }

    /// An item that is greater than this one would not stay.
    pub(crate) fn bound(&self) -> Option<&T> {
        self.bound.as_ref()
    }

    pub(crate) fn add(&mut self, item: T) {
        if self.bound.is_some_and(|bound| item > bound) {
            return;
        }
        self.items.push(item);
        // Cut now and then: that takes the same time for each item, however many there are.
        if self.items.len() > self.most.saturating_mul(4) {
            self.cut();
        }
    }

    fn cut(&mut self) {
        let Some(last) = self.most.checked_sub(1) else {
            return self.items.clear();
        };
        if last < self.items.len() {
            self.items.select_nth_unstable(last);
            self.items.truncate(self.most);
            self.bound = self.items.last().copied();
        }
    }

    pub(crate) fn sorted(mut self) -> Vec<T> {
        self.cut();
        self.items.sort_unstable();
        self.items
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn the_least_are_kept(items in prop::collection::vec(0_u16..500, 0..200), most in 0_usize..30) {
            let mut top = Top::new(most);
            items.iter().for_each(|item| top.add(*item));
            let mut sorted = items.clone();
            sorted.sort_unstable();
            sorted.truncate(most);
            prop_assert_eq!(top.sorted(), sorted);
        }
    }
}
