//! Hit rates.

use std::collections::BTreeMap;

use crate::data::{Kind, Query, Set};

/// How well one engine did. A run gives, for each query, the pages in order.
#[derive(Debug, Default, Clone)]
pub struct Tally {
    pub queries: u32,
    pub top1: u32,
    pub top3: u32,
    pub top10: u32,
}

impl Tally {
    fn add(&mut self, rank: Option<usize>) {
        self.queries += 1;
        let within = |limit| u32::from(rank.is_some_and(|rank| rank < limit));
        self.top1 += within(1);
        self.top3 += within(3);
        self.top10 += within(10);
    }
}

/// The rank of the first wanted page, from 0. Pages that may stand above it do not count.
#[must_use]
pub fn rank(query: &Query, results: &[Option<String>]) -> Option<usize> {
    results
        .iter()
        .filter(|id| !id.as_ref().is_some_and(|id| query.also.contains(id)))
        .position(|id| id.as_ref().is_some_and(|id| query.want.contains(id)))
}

#[derive(Debug, Default)]
pub struct Report {
    pub kinds: BTreeMap<Kind, Tally>,
    pub sets: BTreeMap<Set, Tally>,
    /// Everything but [`Kind::Meaning`], which matching words cannot solve, and [`Kind::Layout`].
    pub words: Tally,
}

impl Report {
    pub fn add(&mut self, query: &Query, rank: Option<usize>) {
        self.kinds.entry(query.kind).or_default().add(rank);
        if !matches!(query.kind, Kind::Meaning | Kind::Layout) {
            self.sets.entry(query.set).or_default().add(rank);
            self.words.add(rank);
        }
    }
}
