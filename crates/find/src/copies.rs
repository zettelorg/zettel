//! Pages that are copies of each other: an import that ran twice, a list that somebody duplicates each week. Ten of them
//! say no more than one, and hide what else there is.

use crate::score::Whole;

/// Puts every page that is the copy of one above it behind the others, in the order they had. `of` says how much of the
/// query a page was found by, and what makes two pages copies: `None` for a page that is no copy of anything. A copy that
/// has every word still comes before a page that lacks one, and a page that is called what was typed stays where it is: it
/// is what was asked for, however many of them there are.
pub fn copies_last<T, K: PartialEq>(
    items: Vec<T>,
    of: impl Fn(&T) -> (Whole, Option<K>),
) -> Vec<T> {
    let mut seen: Vec<K> = Vec::new();
    let mut found = Groups::default();
    for item in items {
        let (whole, key) = of(&item);
        let is_copy = key.as_ref().is_some_and(|key| seen.contains(key)) && whole != Whole::Title;
        seen.extend(key.filter(|_| !is_copy));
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

    fn ordered<'a>(items: &[(&'a str, Whole, Option<u32>)]) -> Vec<&'a str> {
        let ordered = copies_last(items.to_vec(), |(_, whole, content)| (*whole, *content));
        ordered.into_iter().map(|(name, ..)| name).collect()
    }

    #[test]
    fn a_copy_goes_behind_the_others_of_its_kind() {
        let items = [
            ("a", Whole::AsTyped, Some(1)),
            ("a again", Whole::AsTyped, Some(1)),
            ("b", Whole::Respelled, Some(2)),
            ("a in part", Whole::WordMissing, Some(1)),
            ("c", Whole::Scattered, Some(3)),
        ];
        assert_eq!(ordered(&items), ["a", "b", "a again", "c", "a in part"]);
    }

    #[test]
    fn what_was_asked_for_by_its_title_and_what_says_nothing_stay() {
        let items = [
            ("one", Whole::Title, Some(1)),
            ("two", Whole::Title, Some(1)),
            ("empty", Whole::AsTyped, None),
            ("empty as well", Whole::AsTyped, None),
            ("last", Whole::AsTyped, Some(4)),
        ];
        let names = items.map(|(name, ..)| name);
        assert_eq!(ordered(&items), names);
    }
}
