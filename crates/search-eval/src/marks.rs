//! How well one entrance to the search did, kind by kind.

use std::collections::BTreeMap;
use std::fmt;

use crate::birdhouse::{Case, Half, REGRESSIONS};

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

impl Marks {
    /// The better one of each number.
    fn best(&self, other: &Self) -> Self {
        Self {
            queries: self.queries,
            top1: self.top1.max(other.top1),
            top3: self.top3.max(other.top3),
            top10: self.top10.max(other.top10),
            junk: self.junk.min(other.junk),
        }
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
pub struct Table {
    marks: Groups,
    /// By [`Case::also_now`].
    now: Groups,
}

type Groups = BTreeMap<(Half, String, Entrance), Marks>;

impl Table {
    /// Counts what `case` has found: the ids of the pages, the best first.
    pub fn add(&mut self, case: &Case, entrance: Entrance, found: &[&str]) {
        let wanted =
            |left: Vec<&str>| -> Vec<bool> { left.iter().map(|id| case.wants(id)).collect() };
        let (wanted, wanted_now) = (wanted(case.counted(found)), wanted(case.counted_now(found)));
        // The queries that came later are no part of all, so that all of today can be compared with all of before.
        let all = (case.set != REGRESSIONS).then(|| "all".to_owned());
        let groups = [format!("set {}", case.set), case.kind.clone()];
        for group in all.into_iter().chain(groups) {
            let group = (case.half, group, entrance);
            self.now.entry(group.clone()).or_default().add(&wanted_now);
            self.marks.entry(group).or_default().add(&wanted);
        }
    }

    /// The lines of one half: half, group, entrance and marks, between tabs.
    pub fn lines(&self, half: Half) -> impl Iterator<Item = String> {
        let of_half = self.marks.iter().filter(move |((own, ..), _)| *own == half);
        of_half.map(|((half, group, entrance), marks)| {
            format!("{half}\t{group}\t{}\t{marks}", entrance.name())
        })
    }

    /// The marks of a group in both halves together.
    #[must_use]
    pub fn both(&self, group: &str, entrance: Entrance) -> Marks {
        let mut sum = Marks::default();
        for half in [Half::Tune, Half::Held] {
            if let Some(marks) = self.marks.get(&(half, group.to_owned(), entrance)) {
                sum.join(marks);
            }
        }
        sum
    }

    /// The groups that are worse than a line of `floor` says, which [`Self::lines`] has written, by the first judgement of each
    /// query and also by the one of now.
    #[must_use]
    pub fn below(&self, floor: &str) -> Vec<String> {
        let [first, now] = [&self.marks, &self.now].map(by_name);
        let lines = floor.lines().filter(|line| !line.starts_with('#'));
        let holds = |marks: &BTreeMap<String, Marks>, (name, floor): &(String, Marks)| {
            marks.get(name).is_some_and(|marks| marks.hold(floor))
        };
        let is_below =
            |line: &&str| !read(line).is_some_and(|it| holds(&first, &it) || holds(&now, &it));
        let with_now = |line: &str| {
            let now = read(line).and_then(|(name, _)| first.get(&name));
            let now = now.map_or_else(|| "nothing".to_owned(), ToString::to_string);
            format!("{line} is the floor, and now it is {now}")
        };
        lines.filter(is_below).map(with_now).collect()
    }

    /// The lines of one half, each number the better one of now and of `floor`.
    pub fn raised(&self, half: Half, floor: &str) -> Vec<String> {
        let floor: BTreeMap<String, Marks> = floor.lines().filter_map(read).collect();
        let raise = |line: String| {
            let (name, now) = read(&line)?;
            let before = floor.get(&name).filter(|it| it.queries == now.queries);
            Some(format!(
                "{name}\t{}",
                before.map_or(now, |it| it.best(&now))
            ))
        };
        self.lines(half).filter_map(raise).collect()
    }

    /// How many lines there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.marks.len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.marks.is_empty()
    }
}

fn by_name(groups: &Groups) -> BTreeMap<String, Marks> {
    let groups = groups.iter();
    let named = groups.map(|((half, group, entrance), marks)| {
        (format!("{half}\t{group}\t{}", entrance.name()), *marks)
    });
    named.collect()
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
