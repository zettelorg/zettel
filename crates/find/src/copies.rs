//! Pages that are copies of each other: an import that ran twice, a list that somebody duplicates each week. Ten of them
//! say no more than one, and hide what else there is.

use crate::score::Whole;

/// Puts every page that is the copy of one above it behind the others, in the order they had. `of` says how much of the
/// query a page was found by, and what makes two pages copies. A copy that has every word still comes before a page that
/// lacks one.
pub fn copies_last<T, K: PartialEq>(items: Vec<T>, of: impl Fn(&T) -> (Whole, K)) -> Vec<T> {
    let mut seen: Vec<K> = Vec::new();
    let mut found = Groups::default();
    for item in items {
        let (whole, key) = of(&item);
        let is_copy = seen.contains(&key);
        if !is_copy {
            seen.push(key);
        }
        found.group(whole, is_copy).push(item);
    }
    let Groups {
        all,
        copies_with_all,
        some,
        copies_with_some,
    } = found;
    [all, copies_with_all, some, copies_with_some]
        .into_iter()
        .flatten()
        .collect()
}

struct Groups<T> {
    all: Vec<T>,
    copies_with_all: Vec<T>,
    some: Vec<T>,
    copies_with_some: Vec<T>,
}

impl<T> Default for Groups<T> {
    fn default() -> Self {
        Self {
            all: Vec::new(),
            copies_with_all: Vec::new(),
            some: Vec::new(),
            copies_with_some: Vec::new(),
        }
    }
}

impl<T> Groups<T> {
    fn group(&mut self, whole: Whole, is_copy: bool) -> &mut Vec<T> {
        match (whole, is_copy) {
            (Whole::Title | Whole::AsTyped | Whole::Respelled, false) => &mut self.all,
            (Whole::Title | Whole::AsTyped | Whole::Respelled, true) => &mut self.copies_with_all,
            (Whole::Scattered | Whole::WordMissing, false) => &mut self.some,
            (Whole::Scattered | Whole::WordMissing, true) => &mut self.copies_with_some,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_copy_goes_behind_the_others_of_its_kind() {
        let items = vec![
            ("one", Whole::Title),
            ("one", Whole::AsTyped),
            ("two", Whole::AsTyped),
            ("one", Whole::WordMissing),
            ("three", Whole::Scattered),
        ];
        let ordered = copies_last(items, |(name, whole)| (*whole, *name));
        let names: Vec<_> = ordered.into_iter().map(|(name, _)| name).collect();
        assert_eq!(names, ["one", "two", "one", "three", "one"]);
    }
}
