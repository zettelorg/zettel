//! What a search has found so far.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::best::best;
use crate::score::Score;
use crate::steps::Step;

/// What a page is called there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FoundBy {
    Title,
    /// This one of its other names.
    Name(usize),
}

/// The pages that the steps of a search have found, each by a key. Of two pages with the same score the
/// lower key comes first.
#[derive(Debug)]
pub struct Found<K> {
    hits: Vec<Hit<K>>,
    /// The place of each page in `hits`.
    places: BTreeMap<K, usize>,
    steps: Vec<Step>,
}

/// A page that was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hit<K> {
    pub key: K,
    pub score: Score,
    pub by: FoundBy,
    /// The place of its step in [`Found::steps`].
    step: usize,
}

/// The best of all names of a page, the first of equal ones: so the title before the others.
pub fn best_name(names: impl IntoIterator<Item = (Score, FoundBy)>) -> Option<(Score, FoundBy)> {
    let better = |best: (Score, FoundBy), next: (Score, FoundBy)| {
        if next.0 > best.0 { next } else { best }
    };
    names.into_iter().reduce(better)
}

impl<K> Default for Found<K> {
    fn default() -> Self {
        Self {
            hits: Vec::new(),
            places: BTreeMap::new(),
            steps: Vec::new(),
        }
    }
}

impl<K: Copy + Ord> Found<K> {
    /// Begins a step. The next pages are added to it.
    pub fn begin(&mut self, step: Step) {
        self.steps.push(step);
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.hits.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hits.is_empty()
    }

    /// Whether the current step has anything to say about a page. It has not if an earlier one found it,
    /// unless both are readings of the same text.
    #[must_use]
    pub fn wants(&self, key: K) -> bool {
        let looks_again = self.steps.last().is_some_and(|s| s.stage.looks_again());
        looks_again || !self.places.contains_key(&key)
    }

    /// Adds a page to the current step, or if it is there already keeps the better of the two.
    pub fn add(&mut self, key: K, score: Score, by: FoundBy) {
        if !self.wants(key) {
            return;
        }
        let hit = Hit {
            key,
            score,
            by,
            step: self.steps.len().saturating_sub(1),
        };
        let at = self.places.get(&key);
        if let Some(before) = at.and_then(|at| self.hits.get_mut(*at)) {
            if hit.score > before.score {
                *before = hit;
            }
            return;
        }
        self.places.insert(key, self.hits.len());
        self.hits.push(hit);
    }

    /// The best `most` pages in order, each with the step that found it. Those for which `is_wanted` says
    /// no are left out.
    pub fn best(
        &self,
        most: usize,
        is_wanted: impl Fn(&Hit<K>) -> bool,
    ) -> impl Iterator<Item = (Hit<K>, &Step)> {
        let hits = self.hits.iter().copied().filter(|hit| is_wanted(hit));
        let hits = best(hits.collect(), most, |hit| (Reverse(hit.score), hit.key));
        hits.filter_map(|hit| Some((hit, self.steps.get(hit.step)?)))
    }
}
