//! Pages that are copies of each other: an import that ran twice, a list that somebody duplicates each week. Ten of them
//! say no more than one, and hide what else there is.

use crate::score::Whole;

/// What a page says, with its title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Content {
    /// The same number for two pages that say the same.
    pub number: u64,
    /// It has next to no text.
    pub is_little: bool,
}

/// Puts every page that is the copy of one above it behind the others, in the order they had. `of` says how much of the
/// query a page was found by, and what it says. A copy that has every word still comes before a page that lacks one, and a
/// page that is called what was typed stays where it is: it is what was asked for, however many of them there are. Two pages
/// called "Notes" with nothing on them are two pages that somebody may look for. But where a word is missing from them both,
/// the second one is no other guess than the first.
pub fn copies_last<T>(items: Vec<T>, of: impl Fn(&T) -> (Whole, Option<Content>)) -> Vec<T> {
    let mut seen: Vec<Content> = Vec::new();
    let mut found = Groups::default();
    for item in items {
        let (whole, key) = of(&item);
        let can_be_copy = |content: &Content| match whole {
            Whole::Title => false,
            Whole::AsTyped | Whole::Respelled => !content.is_little,
            Whole::Scattered | Whole::WordMissing => true,
        };
        let is_copy = key.is_some_and(|key| can_be_copy(&key) && seen.contains(&key));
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

    fn says(number: u64) -> Option<Content> {
        Some(Content {
            number,
            is_little: false,
        })
    }

    fn ordered<'a>(items: &[(&'a str, Whole, Option<Content>)]) -> Vec<&'a str> {
        let ordered = copies_last(items.to_vec(), |(_, whole, content)| (*whole, *content));
        ordered.into_iter().map(|(name, ..)| name).collect()
    }

    #[test]
    fn a_copy_goes_behind_the_others_of_its_kind() {
        let items = [
            ("a", Whole::AsTyped, says(1)),
            ("a again", Whole::AsTyped, says(1)),
            ("b", Whole::Respelled, says(2)),
            ("a in part", Whole::WordMissing, says(1)),
            ("c", Whole::Scattered, says(3)),
        ];
        assert_eq!(ordered(&items), ["a", "b", "a again", "c", "a in part"]);
    }

    const NOTES: Option<Content> = Some(Content {
        number: 7,
        is_little: true,
    });

    #[test]
    fn of_guesses_that_say_next_to_nothing_one_is_enough() {
        let items = [
            ("notes", Whole::WordMissing, NOTES),
            ("more notes", Whole::WordMissing, NOTES),
            ("garden", Whole::WordMissing, says(1)),
        ];
        assert_eq!(ordered(&items), ["notes", "garden", "more notes"]);
    }

    #[test]
    fn what_was_asked_for_by_its_title_and_what_says_nothing_stay() {
        let items = [
            ("one", Whole::Title, says(1)),
            ("two", Whole::Title, says(1)),
            ("empty", Whole::AsTyped, NOTES),
            ("empty as well", Whole::AsTyped, NOTES),
            ("last", Whole::AsTyped, says(4)),
        ];
        let names = items.map(|(name, ..)| name);
        assert_eq!(ordered(&items), names);
    }
}
