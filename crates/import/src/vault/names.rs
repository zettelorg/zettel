//! Finding a file of a vault by its name, as Obsidian does: a link says no more of a path than is needed.
//!
//! There can be a hundred thousand notes with one name, and as many links to it. So nothing here goes through all that have
//! a name: what a link means is found in as many steps as the number of files has digits.

use unicode_normalization::UnicodeNormalization as _;

/// Between the folders of a path that is written from its end. Nothing in a path is less.
const BETWEEN: char = '\u{1}';

/// How a name is compared: without its case, and an `é` is one whether a system has written it as one sign or as two.
pub(crate) fn folded(name: &str) -> String {
    name.nfc().flat_map(char::to_lowercase).nfc().collect()
}

/// A path from its end: `Trip`, `2026`, `Travel`.
fn from_end(folded: &str) -> String {
    let mut path = String::with_capacity(folded.len());
    for (at, name) in folded.rsplit('/').enumerate() {
        if at > 0 {
            path.push(BETWEEN);
        }
        path.push_str(name);
    }
    path
}

/// Where a file is among those that were given.
pub(super) type Place = u32;

const NOBODY: u32 = u32::MAX;

/// The paths of all files.
#[derive(Debug, Default)]
pub(super) struct Names {
    /// Folded and from the end, sorted.
    paths: Vec<(Box<str>, Place)>,
    /// For each of them how many come before it if several have a name: those with fewer folders above them, and then by
    /// their paths. Above these, the least of every two: see [`Names::best`].
    ranks: Vec<u32>,
    /// The files by that number.
    by_rank: Vec<Place>,
}

impl Names {
    /// What a path takes here beside its letters.
    pub(super) const PER_PATH: usize = 64;

    /// Of these paths, each folded, in their order.
    pub(super) fn of<'p>(paths: impl IntoIterator<Item = &'p str>) -> Self {
        let paths = paths.into_iter();
        let mut paths: Vec<(Box<str>, Place)> = (0..)
            .zip(paths)
            .map(|(place, path)| (from_end(&folded(path)).into(), place))
            .collect();
        paths.sort_unstable();
        let mut order: Vec<usize> = (0..paths.len()).collect();
        let depth = |at: &usize| {
            let path = paths.get(*at).map(|(path, _)| &**path);
            path.map_or(0, |path| path.matches(BETWEEN).count())
        };
        order.sort_by_cached_key(|at| (depth(at), *at));
        let size = paths.len().next_power_of_two();
        let mut ranks = vec![NOBODY; 2 * size];
        let mut by_rank = Vec::with_capacity(paths.len());
        for (rank, at) in (0..).zip(order) {
            if let (Some(place), Some((_, file))) = (ranks.get_mut(size + at), paths.get(at)) {
                *place = rank;
                by_rank.push(*file);
            }
        }
        for at in (1..size).rev() {
            let of = |ranks: &[u32], at: usize| ranks.get(at).copied().unwrap_or(NOBODY);
            let least = of(&ranks, 2 * at).min(of(&ranks, 2 * at + 1));
            if let Some(place) = ranks.get_mut(at) {
                *place = least;
            }
        }
        Self {
            paths,
            ranks,
            by_rank,
        }
    }

    /// The file with this path.
    pub(super) fn exact(&self, path: &str) -> Option<Place> {
        let path = from_end(&folded(path));
        let from = self.paths.partition_point(|(other, _)| **other < *path);
        let (found, place) = self.paths.get(from)?;
        (**found == *path).then_some(*place)
    }

    /// The file whose path ends like this: the one with the fewest folders above it.
    pub(super) fn ending(&self, path: &str) -> Option<Place> {
        let path = from_end(&folded(path));
        let further = format!("{path}{BETWEEN}");
        let past = format!("{path}\u{2}");
        let from = self.paths.partition_point(|(other, _)| **other < *path);
        let is_it = self
            .paths
            .get(from)
            .is_some_and(|(found, _)| **found == *path);
        // Several can have one path when its case is left out.
        let begin = match is_it {
            true => from,
            false => self.paths.partition_point(|(other, _)| **other < *further),
        };
        let end = self.paths.partition_point(|(other, _)| **other < *past);
        self.best(begin, end)
    }

    /// The first in rank of a stretch of the paths.
    fn best(&self, from: usize, to: usize) -> Option<Place> {
        let size = self.ranks.len() / 2;
        let (mut from, mut to) = (from + size, to + size);
        let mut best = NOBODY;
        let of = |at: usize| self.ranks.get(at).copied().unwrap_or(NOBODY);
        while from < to {
            if from % 2 == 1 {
                best = best.min(of(from));
                from += 1;
            }
            if to % 2 == 1 {
                to -= 1;
                best = best.min(of(to));
            }
            from /= 2;
            to /= 2;
        }
        self.by_rank.get(usize::try_from(best).ok()?).copied()
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    #[test]
    fn a_name_is_found_whatever_its_case_and_its_accents() {
        let names = Names::of(["Travel/Café.md", "a/b/Plan.md", "z/Plan.md", "Plan 2.md"]);
        assert_eq!(names.exact("travel/cafe\u{301}.MD"), Some(0));
        assert_eq!(names.exact("cafe\u{301}.md"), None);
        assert_eq!(names.ending("CAFÉ.md"), Some(0));
        // The one with fewer folders above it.
        assert_eq!(names.ending("plan.md"), Some(2));
        assert_eq!(names.ending("b/plan.md"), Some(1));
        assert_eq!(names.ending("lan.md"), None);
        assert_eq!(names.ending(""), None);
    }

    proptest! {
        /// What is found in a few steps is what somebody finds who looks at each.
        #[test]
        fn the_first_of_those_with_a_name_is_found(
            paths in prop::collection::btree_set("[ab](/[ab]){0,3}", 1..40),
            wanted in "[ab](/[ab]){0,2}",
        ) {
            let paths: Vec<String> = paths.into_iter().collect();
            let names = Names::of(paths.iter().map(String::as_str));
            let fits = |path: &str| path == wanted || path.ends_with(&format!("/{wanted}"));
            let least = paths.iter().filter(|path| fits(path)).map(|path| path.matches('/').count()).min();
            let found = names.ending(&wanted).map(|at| paths[usize::try_from(at).unwrap()].as_str());
            prop_assert_eq!(found.map(|path| path.matches('/').count()), least);
            prop_assert!(found.is_none_or(fits));
            let place = paths.iter().position(|path| *path == wanted);
            prop_assert_eq!(names.exact(&wanted).map(|at| usize::try_from(at).unwrap()), place);
        }
    }
}
