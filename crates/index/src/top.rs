//! The least of many, without keeping all.

/// The `most` least items.
#[derive(Debug)]
pub(crate) struct Top<T> {
    most: usize,
    items: Vec<T>,
}

impl<T: Ord> Top<T> {
    pub(crate) fn new(most: usize) -> Self {
        Self {
            most,
            items: Vec::new(),
        }
    }

    pub(crate) fn add(&mut self, item: T) {
        self.items.push(item);
        // Cut now and then: that takes the same time for each item, however many there are.
        if self.items.len() > self.most.saturating_mul(4) {
            self.cut();
        }
    }

    fn cut(&mut self) {
        if self.most < self.items.len() {
            self.items.select_nth_unstable(self.most);
            self.items.truncate(self.most);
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
