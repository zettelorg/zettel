//! What a search has found so far.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::best::best;
use crate::score::Score;
use crate::stage::Certainty;
use crate::steps::Step;

/// What a page is called there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FoundBy {
    Title,
    /// This one of its other names.
    Name(usize),
}

/// The pages that the steps of a search have found, each by a key. A page that has all that was typed
/// comes before every guess, whatever their scores. Of two pages that are equal the lower key comes first.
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
    pub certainty: Certainty,
    /// The place of its step in [`Found::steps`].
    step: usize,
}

/// Where a page stands but for its key. A lower one comes first.
type Rank = (Certainty, Reverse<Score>);

impl<K> Hit<K> {
    const fn rank(&self) -> Rank {
        (self.certainty, Reverse(self.score))
    }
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
        let Some(step) = self.steps.last().filter(|_| self.wants(key)) else {
            return;
        };
        let hit = Hit {
            key,
            score,
            by,
            certainty: step.certainty(),
            step: self.steps.len().saturating_sub(1),
        };
        let at = self.places.get(&key);
        if let Some(before) = at.and_then(|at| self.hits.get_mut(*at)) {
            if hit.rank() < before.rank() {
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
        self.best_by(most, is_wanted, |_, _, _| 0)
    }

    /// The same, where `above` decides between pages that are equal, and only between those. It is
    /// asked, with the number of the step that found the page and the step, how much the pages above it
    /// have of what was typed, and the page with more comes first. It is asked about nothing when no
    /// two of the best are equal.
    pub fn best_by(
        &self,
        most: usize,
        is_wanted: impl Fn(&Hit<K>) -> bool,
        mut above: impl FnMut(&Hit<K>, usize, &Step) -> u32,
    ) -> impl Iterator<Item = (Hit<K>, &Step)> {
        let hits = self.hits.iter().copied().filter(|hit| is_wanted(hit));
        let hits: Vec<Hit<K>> = hits.collect();
        let place = |hit: &Hit<K>| (hit.rank(), hit.key);
        let first: Vec<Hit<K>> = best(hits.clone(), most, place).collect();
        let chosen = match first.last().map(Hit::rank) {
            Some(last) if has_equals(&first, &hits, last) => {
                // Everything that is not worse than the last of the best could take its place.
                let level = hits.into_iter().filter(|hit| hit.rank() <= last);
                let weighed = level.map(|hit| {
                    let step = self.steps.get(hit.step);
                    (hit, step.map_or(0, |step| above(&hit, hit.step, step)))
                });
                let key = |(hit, has): &(Hit<K>, u32)| (hit.rank(), Reverse(*has), hit.key);
                let chosen = best(weighed.collect(), most, key);
                chosen.map(|(hit, _)| hit).collect()
            }
            Some(_) | None => first,
        };
        let step = |hit: Hit<K>| Some((hit, self.steps.get(hit.step)?));
        chosen.into_iter().filter_map(step)
    }
}

/// Whether two of the best are equal, or one of them and a page that was left out: only then is there
/// anything to decide.
fn has_equals<K>(first: &[Hit<K>], all: &[Hit<K>], last: Rank) -> bool {
    let mut among = first.iter().zip(first.iter().skip(1));
    let scored = |hits: &[Hit<K>]| hits.iter().filter(|hit| hit.rank() == last).count();
    among.any(|(one, next)| one.rank() == next.rank()) || scored(all) > scored(first)
}
