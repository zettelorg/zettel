//! Sets of pages in one segment, by their place in it.

use tantivy::DocId;

/// A set of pages of one segment. It takes one bit for each page of the segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Docs(Box<[u64]>);

fn place(doc: DocId) -> (usize, u64) {
    let word = usize::try_from(doc / u64::BITS).unwrap_or(usize::MAX);
    (word, 1 << (doc % u64::BITS))
}

impl Docs {
    /// None of a segment with `count` pages.
    pub(crate) fn none(count: DocId) -> Self {
        let words = usize::try_from(count.div_ceil(u64::BITS)).unwrap_or(usize::MAX);
        Self(vec![0; words].into_boxed_slice())
    }

    /// How many pages there is room for, or a few more.
    pub(crate) fn room(&self) -> usize {
        self.0.len() * usize::try_from(u64::BITS).unwrap_or_default()
    }

    pub(crate) fn insert(&mut self, doc: DocId) {
        let (at, bit) = place(doc);
        if let Some(word) = self.0.get_mut(at) {
            *word |= bit;
        }
    }

    pub(crate) fn has(&self, doc: DocId) -> bool {
        let (at, bit) = place(doc);
        self.0.get(at).is_some_and(|word| word & bit != 0)
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.0.iter().all(|word| *word == 0)
    }

    pub(crate) fn count(&self) -> u32 {
        self.0.iter().map(|word| word.count_ones()).sum()
    }

    /// Adds those of `other`.
    pub(crate) fn join(&mut self, other: &Self) {
        self.change(other, |own, other| own | other);
    }

    /// Keeps only those that are also in `other`.
    pub(crate) fn keep(&mut self, other: &Self) {
        self.change(other, |own, other| own & other);
    }

    pub(crate) fn leave_out(&mut self, other: &Self) {
        self.change(other, |own, other| own & !other);
    }

    pub(crate) fn remove(&mut self, doc: DocId) {
        let (at, bit) = place(doc);
        if let Some(word) = self.0.get_mut(at) {
            *word &= !bit;
        }
    }

    fn change(&mut self, other: &Self, change: impl Fn(u64, u64) -> u64) {
        for (own, other) in self.0.iter_mut().zip(&other.0) {
            *own = change(*own, *other);
        }
    }

    /// In order.
    pub(crate) fn iter(&self) -> impl Iterator<Item = DocId> {
        self.iter_from(0)
    }

    /// Those from `first` on, in order. It has to be a multiple of 64.
    pub(crate) fn iter_from(&self, first: DocId) -> impl Iterator<Item = DocId> {
        let (at, _) = place(first);
        let words = self.0.get(at..).unwrap_or_default();
        (first / u64::BITS..)
            .zip(words)
            .flat_map(|(at, word)| Bits {
                start: at * u64::BITS,
                left: *word,
            })
    }
}

struct Bits {
    start: DocId,
    left: u64,
}

impl Iterator for Bits {
    type Item = DocId;

    fn next(&mut self) -> Option<DocId> {
        if self.left == 0 {
            return None;
        }
        let bit = self.left.trailing_zeros();
        self.left &= self.left - 1;
        Some(self.start + bit)
    }
}

/// The pages of `within` that are in at least `sets.len() - missing` of the sets.
pub(crate) fn in_most(sets: &[Docs], missing: usize, within: &Docs) -> Docs {
    // At each place `n` those that were missing from at most `n` sets so far.
    let mut lacking = vec![within.clone(); missing + 1];
    for set in sets {
        for at in (0..lacking.len()).rev() {
            let one_less = at
                .checked_sub(1)
                .and_then(|less| lacking.get(less))
                .cloned();
            if let Some(docs) = lacking.get_mut(at) {
                docs.keep(set);
                if let Some(one_less) = one_less {
                    docs.join(&one_less);
                }
            }
        }
    }
    lacking.pop().unwrap_or_else(|| Docs::none(0))
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const COUNT: DocId = 200;

    fn set(docs: &[DocId]) -> Docs {
        let mut set = Docs::none(COUNT);
        docs.iter().for_each(|doc| set.insert(*doc));
        set
    }

    proptest! {
        #[test]
        fn a_set_has_what_was_put_in(mut docs in prop::collection::vec(0..COUNT, 0..60)) {
            let set = set(&docs);
            docs.sort_unstable();
            docs.dedup();
            prop_assert_eq!(set.iter().collect::<Vec<_>>(), docs.clone());
            if let Some(doc) = docs.first() {
                let mut less = set.clone();
                less.remove(*doc);
                prop_assert_eq!(less.iter().collect::<Vec<_>>(), &docs[1..]);
            }
            prop_assert_eq!(usize::try_from(set.count()).unwrap(), docs.len());
            for doc in 0..COUNT {
                prop_assert_eq!(set.has(doc), docs.contains(&doc));
            }
        }

        #[test]
        fn pages_in_most_sets_are_counted(
            sets in prop::collection::vec(prop::collection::vec(0..COUNT, 0..150), 1..6),
            missing in 0_usize..3,
        ) {
            let sets: Vec<Docs> = sets.iter().map(|docs| set(docs)).collect();
            let within = set(&(0..COUNT).step_by(2).collect::<Vec<_>>());
            let found = in_most(&sets, missing, &within);
            for doc in 0..COUNT {
                let lacking = sets.iter().filter(|set| !set.has(doc)).count();
                prop_assert_eq!(found.has(doc), within.has(doc) && lacking <= missing);
            }
        }
    }
}
