//! How well one entrance to the search did, kind by kind.

use std::collections::BTreeMap;
use std::fmt;

use crate::birdhouse::{Case, Half, REVIEW};

/// The hits that are looked at. Nobody reads further.
const LOOKED_AT: usize = 10;

/// Where a person or a program asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Entrance {
    /// The answer of the server to a text that is typed to its end, as a program gets it.
    Route,
    /// The titles that the browser finds by itself.
    Titles,
    /// What the quick switcher shows once the server has answered.
    Switcher,
}

impl Entrance {
    pub const ALL: [Self; 3] = [Self::Route, Self::Titles, Self::Switcher];

    const fn name(self) -> &'static str {
        match self {
            Self::Route => "route",
            Self::Titles => "titles",
            Self::Switcher => "switcher",
        }
    }
}

/// How many queries found their page, and what else they found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks {
    pub queries: u32,
    pub top1: u32,
    pub top3: u32,
    pub top10: u32,
    /// The pages that nobody wants above the first wanted one, among the first ten.
    pub junk: u32,
}

impl Marks {
    /// Counts what one query has found, given as whether each hit is wanted. What may stand above is left out before.
    fn add(&mut self, wanted: &[bool]) {
        let rank = wanted.iter().position(|is_wanted| *is_wanted);
        let within = |limit| u32::from(rank.is_some_and(|rank| rank < limit));
        self.queries += 1;
        self.top1 += within(1);
        self.top3 += within(3);
        self.top10 += within(LOOKED_AT);
        let above = rank.unwrap_or(wanted.len()).min(LOOKED_AT);
        self.junk += u32::try_from(above).unwrap_or(u32::MAX);
    }

    fn join(&mut self, other: &Self) {
        self.queries += other.queries;
        self.top1 += other.top1;
        self.top3 += other.top3;
        self.top10 += other.top10;
        self.junk += other.junk;
    }

    /// Whether these are at least as good as `floor`.
    #[must_use]
    pub const fn hold(&self, floor: &Self) -> bool {
        self.queries == floor.queries
            && self.top1 >= floor.top1
            && self.top3 >= floor.top3
            && self.top10 >= floor.top10
            && self.junk <= floor.junk
    }
}

impl fmt::Display for Marks {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Self {
            queries,
            top1,
            top3,
            top10,
            junk,
        } = self;
        write!(f, "{queries}\t{top1}\t{top3}\t{top10}\t{junk}")
    }
}

/// The marks of a group of queries: one kind, one set, or all.
#[derive(Debug, Clone, Default)]
pub struct Table(BTreeMap<(Half, String, Entrance), Marks>);

impl Table {
    /// Counts what `case` has found: the ids of the pages, the best first.
    pub fn add(&mut self, case: &Case, entrance: Entrance, found: &[&str]) {
        let left = case.counted(found);
        let wanted: Vec<bool> = left.iter().map(|id| case.wants(id)).collect();
        // The queries that came later are no part of all, so that all of today can be compared with all of before.
        let all = (case.set != REVIEW).then(|| "all".to_owned());
        let groups = [format!("set {}", case.set), case.kind.clone()];
        for group in all.into_iter().chain(groups) {
            let marks = self.0.entry((case.half, group, entrance)).or_default();
            marks.add(&wanted);
        }
    }

    /// The lines of one half: half, group, entrance and marks, between tabs.
    pub fn lines(&self, half: Half) -> impl Iterator<Item = String> {
        let of_half = self.0.iter().filter(move |((own, ..), _)| *own == half);
        of_half.map(|((half, group, entrance), marks)| {
            format!("{half}\t{group}\t{}\t{marks}", entrance.name())
        })
    }

    /// The marks of a group in both halves together.
    #[must_use]
    pub fn both(&self, group: &str, entrance: Entrance) -> Marks {
        let mut sum = Marks::default();
        for half in [Half::Tune, Half::Held] {
            if let Some(marks) = self.0.get(&(half, group.to_owned(), entrance)) {
                sum.join(marks);
            }
        }
        sum
    }

    /// The groups that are worse than a line of `floor` says, which [`Self::lines`] has written.
    #[must_use]
    pub fn below(&self, floor: &str) -> Vec<String> {
        let now: BTreeMap<String, Marks> = self
            .0
            .iter()
            .map(|((half, group, entrance), marks)| {
                (format!("{half}\t{group}\t{}", entrance.name()), *marks)
            })
            .collect();
        let lines = floor.lines().filter(|line| !line.starts_with('#'));
        let is_below = |line: &&str| {
            let floor = read(line);
            !floor.is_some_and(|(name, floor)| now.get(&name).is_some_and(|now| now.hold(&floor)))
        };
        let with_now = |line: &str| {
            let now = read(line).and_then(|(name, _)| now.get(&name));
            let now = now.map_or_else(|| "nothing".to_owned(), ToString::to_string);
            format!("{line} is the floor, and now it is {now}")
        };
        lines.filter(is_below).map(with_now).collect()
    }

    /// How many lines there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A line as [`Table::lines`] writes it.
fn read(line: &str) -> Option<(String, Marks)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let (name, marks) = fields.split_at_checked(3)?;
    let marks: Vec<u32> = marks.iter().filter_map(|mark| mark.parse().ok()).collect();
    let [queries, top1, top3, top10, junk] = *marks.as_slice() else {
        return None;
    };
    let marks = Marks {
        queries,
        top1,
        top3,
        top10,
        junk,
    };
    Some((name.join("\t"), marks))
}
