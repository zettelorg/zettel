//! Hit rates.

use std::collections::BTreeMap;
use std::fmt::Write as _;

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

    #[must_use]
    pub fn percent(hits: u32, of: u32) -> f64 {
        100.0 * f64::from(hits) / f64::from(of.max(1))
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

    #[must_use]
    pub fn render(&self) -> String {
        let mut out =
            String::from("| | queries | top 1 | top 3 | top 10 |\n|---|---|---|---|---|\n");
        let mut line = |name: String, t: &Tally| {
            let p = |hits| Tally::percent(hits, t.queries);
            let _ = writeln!(
                out,
                "| {name} | {} | {:.0} | {:.0} | {:.0} |",
                t.queries,
                p(t.top1),
                p(t.top3),
                p(t.top10)
            );
        };
        for (kind, tally) in &self.kinds {
            line(format!("{kind:?}"), tally);
        }
        for (set, tally) in &self.sets {
            line(format!("**{set:?}** (without Meaning)"), tally);
        }
        line("**All** (without Meaning)".to_owned(), &self.words);
        out
    }
}
