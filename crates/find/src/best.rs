//! Taking the best few.

/// The `most` items with the least keys, the least first. Of equal ones the order is open.
///
/// It looks through all items for each one it takes. For few that is as fast as sorting, and the code
/// for sorting would be a tenth of the file that browsers download.
pub(crate) fn best<T, K: PartialOrd>(
    mut items: Vec<T>,
    most: usize,
    key: impl Fn(&T) -> K,
) -> impl Iterator<Item = T> {
    std::iter::from_fn(move || {
        let mut least: Option<(usize, K)> = None;
        for (at, item) in items.iter().enumerate() {
            let key = key(item);
            if least.as_ref().is_none_or(|(_, least)| key < *least) {
                least = Some((at, key));
            }
        }
        least.map(|(at, _)| items.swap_remove(at))
    })
    .take(most)
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    proptest! {
        #[test]
        fn the_best_are_those_that_sorting_puts_first(
            items in prop::collection::vec(0_u8..40, 0..30),
            most in 0_usize..40,
        ) {
            let mut sorted = items.clone();
            sorted.sort_unstable();
            sorted.truncate(most);
            prop_assert_eq!(best(items, most, |item| *item).collect::<Vec<_>>(), sorted);
        }
    }
}
