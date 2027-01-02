//! Which row of a database is which, where two files tell of it and neither has an id: a CSV has none.
//!
//! Rows are the same by their titles, and of several with one title by all that both files say. What two files write in another way,
//! such as a relation, says nothing of that. **Nobody guesses**: where rows still cannot be told apart, [`found`] says in
//! which columns they differ, and what stands there is no value of any of them.

use std::collections::HashMap;
use std::collections::hash_map::Entry;

use super::tables::RawRow;

/// Only the letters and digits of a text, which are the same in the name of a file, in a table and on a page.
pub(super) fn plain(text: &str) -> String {
    let letters = text.chars().filter(|c| c.is_alphanumeric());
    letters.flat_map(char::to_lowercase).collect()
}

/// Rows that say the same wherever it can be compared. Any of ours can be any of theirs.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Part {
    pub(super) ours: Vec<usize>,
    pub(super) theirs: Vec<usize>,
}

/// All rows with one title.
#[derive(Debug, PartialEq, Eq)]
struct Alike {
    parts: Vec<Part>,
    /// The columns of theirs that were compared, in order.
    compared: Vec<usize>,
}

/// What the rows of a part say in one column.
#[derive(Clone, Default)]
struct Told<'r> {
    first: &'r str,
    values: usize,
    differs: bool,
}

impl Alike {
    /// The columns of theirs in which nobody knows what each of ours has, and how many values there are in each.
    fn unsure(&self, part: &Part, theirs: &[&RawRow]) -> Vec<(usize, usize)> {
        if part.ours.is_empty() {
            return Vec::new();
        }
        let mut told: Vec<Told<'_>> = Vec::new();
        for row in part.theirs.iter().filter_map(|row| theirs.get(*row)) {
            if told.len() < row.cells.len() {
                told.resize(row.cells.len(), Told::default());
            }
            let cells = told.iter_mut().zip(&row.cells);
            for (told, cell) in cells.filter(|(_, cell)| !cell.is_empty()) {
                let text = cell.text.trim();
                told.differs |= told.values > 0 && told.first != text;
                told.first = text;
                told.values += 1;
            }
        }
        // One of ours has no row there, and nobody knows which.
        let is_one_gone = part.ours.len() > part.theirs.len();
        let told = told.into_iter().enumerate();
        let unsure = told.filter(|(column, told)| {
            let is_compared = self.compared.binary_search(column).is_ok();
            let is_everywhere = told.values == part.theirs.len() && !told.differs;
            told.values > 0 && (!is_everywhere || (is_one_gone && !is_compared))
        });
        unsure.map(|(column, told)| (column, told.values)).collect()
    }
}

/// Puts the rows of two lists together that are the same. `shared` are the places of each column that both have: in ours, and in
/// theirs.
fn alike(ours: &[&RawRow], theirs: &[&RawRow], shared: &[(usize, usize)]) -> Vec<Alike> {
    let mut places: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<Part> = Vec::new();
    let rows = theirs.iter().enumerate().map(|(at, row)| (at, row, false));
    let rows = rows.chain(ours.iter().enumerate().map(|(at, row)| (at, row, true)));
    for (at, row, is_ours) in rows {
        let place = *places.entry(plain(&row.title)).or_insert(groups.len());
        if place == groups.len() {
            groups.push(Part::default());
        }
        if let Some(group) = groups.get_mut(place) {
            group.push(at, is_ours);
        }
    }
    let mut shared = shared.to_vec();
    shared.sort_by_key(|(_, theirs)| *theirs);
    let cells = theirs.iter().map(|row| row.cells.len() + 1);
    let mut compare = Compare {
        ours,
        theirs,
        shared,
        steps: cells.sum::<usize>().saturating_mul(4),
    };
    let groups = groups.into_iter();
    groups.map(|group| compare.tell_apart(group)).collect()
}

impl Part {
    fn push(&mut self, row: usize, is_ours: bool) {
        match is_ours {
            true => self.ours.push(row),
            false => self.theirs.push(row),
        }
    }

    fn len(&self) -> usize {
        self.ours.len() + self.theirs.len()
    }
}

/// A part, and the columns of theirs in which nobody knows what each of ours has, with how many values there are in each.
pub(super) type Found = (Part, Vec<(usize, usize)>);

/// The same as [`alike`], with what is unsure of each part.
pub(super) fn found(ours: &[&RawRow], theirs: &[&RawRow], shared: &[(usize, usize)]) -> Vec<Found> {
    let mut found = Vec::new();
    for mut alike in alike(ours, theirs, shared) {
        let parts = std::mem::take(&mut alike.parts);
        found.extend(parts.into_iter().map(|part| {
            let unsure = alike.unsure(&part, theirs);
            (part, unsure)
        }));
    }
    found
}

struct Compare<'r> {
    ours: &'r [&'r RawRow],
    theirs: &'r [&'r RawRow],
    /// By the places in theirs.
    shared: Vec<(usize, usize)>,
    /// How many cells may still be looked at. A table whose rows are as long as its first line needs half of it. In another one,
    /// where one row is a thousand cells long and a million are empty, some are not told apart, and that is said of them.
    steps: usize,
}

impl Compare<'_> {
    fn tell_apart(&mut self, group: Part) -> Alike {
        let (ours, theirs) = (self.ours, self.theirs);
        let size = group.len();
        let is_plain = group.ours.is_empty() || group.theirs.is_empty() || size == 2;
        let long = group.theirs.iter().filter_map(|row| theirs.get(*row));
        let longest = long.map(|row| row.cells.len()).max().unwrap_or_default();
        let mut alike = Alike {
            parts: vec![group],
            compared: Vec::new(),
        };
        if is_plain {
            return alike;
        }
        let title = |row: &RawRow| row.title.trim().to_owned();
        if let Some(finer) = finer(&alike.parts, |at, is_ours| {
            let rows = if is_ours { ours } else { theirs };
            rows.get(at).map(|row| title(row)).unwrap_or_default()
        }) {
            alike.parts = finer;
        }
        let shared = self.shared.iter();
        for (our, their) in shared.take_while(|(_, their)| *their < longest) {
            let Some(left) = self.steps.checked_sub(size) else {
                break;
            };
            self.steps = left;
            let said = |at: usize, is_ours: bool| {
                let (rows, column) = match is_ours {
                    true => (ours, *our),
                    false => (theirs, *their),
                };
                let cell = rows.get(at).and_then(|row| row.cells.get(column));
                cell.map(|cell| plain(&cell.text)).unwrap_or_default()
            };
            if let Some(finer) = finer(&alike.parts, said) {
                alike.parts = finer;
                alike.compared.push(*their);
            }
        }
        alike
    }
}

/// The parts by what their rows say in one more column. `None` if there is a row whose like is missing in the other list then: the
/// two do not write it in the same way.
fn finer(parts: &[Part], said: impl Fn(usize, bool) -> String) -> Option<Vec<Part>> {
    let mut finer = Vec::with_capacity(parts.len());
    for part in parts {
        let begin = finer.len();
        let mut places: HashMap<String, usize> = HashMap::new();
        let theirs = part.theirs.iter().map(|row| (*row, false));
        for (row, is_ours) in theirs.chain(part.ours.iter().map(|row| (*row, true))) {
            let place = match places.entry(said(row, is_ours)) {
                Entry::Occupied(known) => *known.get(),
                Entry::Vacant(new) => {
                    finer.push(Part::default());
                    *new.insert(finer.len() - 1)
                }
            };
            finer.get_mut(place)?.push(row, is_ours);
        }
        // The shorter list is a part of the longer one, or the two are as long.
        let wanted = part.ours.len().cmp(&part.theirs.len());
        let made = finer.get(begin..)?;
        let fits = |part: &Part| {
            let is = part.ours.len().cmp(&part.theirs.len());
            is.is_eq() || is == wanted
        };
        if !made.iter().all(fits) {
            return None;
        }
    }
    Some(finer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::notion::cells::Raw;

    fn rows(rows: &[(&str, &[&str])]) -> Vec<RawRow> {
        let rows = rows.iter().map(|(title, cells)| RawRow {
            title: (*title).to_owned(),
            id: None,
            cells: cells.iter().map(|it| Raw::of((*it).to_owned())).collect(),
        });
        rows.collect()
    }

    fn compared(ours: &[RawRow], theirs: &[RawRow], columns: usize) -> Vec<Alike> {
        let (ours, theirs): (Vec<_>, Vec<_>) = (ours.iter().collect(), theirs.iter().collect());
        let shared: Vec<_> = (0..columns).map(|at| (at, at)).collect();
        alike(&ours, &theirs, &shared)
    }

    fn part(ours: &[usize], theirs: &[usize]) -> Part {
        Part {
            ours: ours.to_vec(),
            theirs: theirs.to_vec(),
        }
    }

    #[test]
    fn rows_with_one_title_are_told_apart_by_what_both_say() {
        // The second column is written in another way, and the third is not shared.
        let ours = rows(&[("Tea", &["1,200", "Ana"]), ("tea ", &["3", "Ben"])]);
        let theirs = rows(&[
            ("Tea", &["3", "Ben (x.md)", "b"]),
            ("Tea", &["1200", "Ana (y.md)", "a"]),
        ]);
        let found = compared(&ours, &theirs, 2);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].parts, [part(&[1], &[0]), part(&[0], &[1])]);
        assert_eq!(found[0].compared, [0]);
        let theirs: Vec<_> = theirs.iter().collect();
        assert!(found[0].unsure(&found[0].parts[0], &theirs).is_empty());
    }

    #[test]
    fn nobody_guesses_which_of_two_that_say_the_same_is_which() {
        let ours = rows(&[("", &["1"]), ("", &["1"])]);
        let of = |theirs: &[RawRow]| {
            let found = compared(&ours, theirs, 1);
            let theirs: Vec<_> = theirs.iter().collect();
            let mut all = Vec::new();
            for part in &found[0].parts {
                all.extend(found[0].unsure(part, &theirs));
            }
            all
        };
        assert_eq!(of(&rows(&[("", &["1", "a"]), ("", &["1", "a"])])), []);
        assert_eq!(of(&rows(&[("", &["1", "a"]), ("", &["1", "b"])])), [(1, 2)]);
        assert_eq!(of(&rows(&[("", &["1", "a"]), ("", &["1"])])), [(1, 1)]);
        // One of the two is missing there, and nobody knows which.
        assert_eq!(of(&rows(&[("", &["1", "a"])])), [(1, 1)]);
        // One more is there, which says something else.
        let more = [
            ("", &["1", "a"] as &[_]),
            ("", &["2", "b"]),
            ("", &["1", "a"]),
        ];
        assert_eq!(of(&rows(&more)), []);
    }

    /// Counted, and not timed: no row is compared with each of the others.
    #[test]
    fn very_many_rows_with_one_title_take_no_more_than_their_share() {
        const MANY: usize = 3_000;
        let row = |at: usize| RawRow {
            title: String::new(),
            id: None,
            cells: vec![Raw::of(at.to_string()), Raw::of("x".to_owned())],
        };
        let ours: Vec<_> = (0..MANY).map(row).collect();
        let mut theirs: Vec<_> = (0..MANY).rev().map(row).collect();
        let found = compared(&ours, &theirs, 2);
        let is_found = |part: &Part| part.ours[0] + part.theirs[0] == MANY - 1 && part.len() == 2;
        assert_eq!(found[0].parts.len(), MANY);
        assert!(found[0].parts.iter().all(is_found));
        // One row can be very long, and all others empty: then not every column is looked at.
        theirs[0].cells.resize_with(MANY, Raw::default);
        for row in &mut theirs[1..] {
            row.cells.clear();
        }
        let found = compared(&ours, &theirs, MANY);
        assert!(found[0].compared.len() <= 8, "{:?}", found[0].compared);
    }
}
