//! What a search has found so far.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use crate::best::best;
use crate::score::{Score, Whole};
use crate::stage::{Certainty, Stage};
use crate::steps::{Judged, Step};

/// What a page is called there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FoundBy {
    Title,
    /// This one of its other names.
    Name(usize),
}

/// The pages that the steps of a search have found, each by a key. Of two pages that are equal the lower key comes first.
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
    pub whole: Whole,
    /// The place of its step in [`Found::steps`].
    step: usize,
}

/// The best of all names of a page, the first of equal ones: so the title before the others.
pub fn best_name(names: impl IntoIterator<Item = (Judged, FoundBy)>) -> Option<(Judged, FoundBy)> {
    let better = |best: (Judged, FoundBy), next: (Judged, FoundBy)| {
        if next.0.score > best.0.score {
            next
        } else {
            best
        }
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

    /// How many of them are sure. The others keep nobody from looking further.
    #[must_use]
    pub fn sure(&self) -> usize {
        self.sure_ones().count()
    }

    /// Those that are sure, in no order.
    pub fn sure_ones(&self) -> impl Iterator<Item = K> {
        let sure = self.hits.iter();
        let sure = sure.filter(|hit| hit.certainty == Certainty::Complete);
        sure.map(|hit| hit.key)
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.hits.is_empty()
    }

    /// Whether the current step has anything to say about a page. It has not if the page is sure already, unless both are
    /// readings of the same text.
    #[must_use]
    pub fn wants(&self, key: K) -> bool {
        let is_reading = |step: &Step| match step.stage {
            Stage::Title | Stage::InTitle | Stage::Typed => true,
            Stage::InParts | Stage::Inside | Stage::Respelled | Stage::SomeMissing => false,
        };
        let known = self.places.get(&key).and_then(|at| self.hits.get(*at));
        known.is_none_or(|hit| {
            hit.certainty == Certainty::Guessed || self.steps.last().is_some_and(is_reading)
        })
    }

    /// Adds a page to the current step, or if it is there already keeps the better of the two.
    pub fn add(&mut self, key: K, Judged { score, whole }: Judged, by: FoundBy) {
        if !self.wants(key) {
            return;
        }
        let hit = Hit {
            key,
            score,
            by,
            certainty: score.certainty(),
            whole,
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
        let place = |hit: &Hit<K>| (Reverse(hit.score), hit.key);
        let step = |hit: Hit<K>| Some((hit, self.steps.get(hit.step)?));
        best(hits.collect(), most, place).filter_map(step)
    }
}
