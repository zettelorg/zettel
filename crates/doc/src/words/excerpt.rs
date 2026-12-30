//! What is quoted from a page for somebody who has named words that are not there.

use std::collections::HashMap;
use std::fmt;
use std::ops::Range;

use super::fold::{Atoms, folded, shows_nothing};

/// What a line of a text ends with: a page as text has [`BLOCK_END`] between two blocks.
const LINE_ENDS: [char; 2] = ['\n', BLOCK_END];

/// Stands between two blocks where a page is searched as text. No text of a page has it.
pub(super) const BLOCK_END: char = '\0';

/// Stands where something was cut off.
const CUT: char = '…';

/// The most characters that are shown around a place, on each side of it.
const AROUND: usize = 40;

/// The most lines that are shown, or places.
pub(super) const SHOWN: usize = 3;

/// A piece of a page, as it is there: a line, or as much of a long one as is needed to find it. Where something
/// was cut off, there is a `…`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Excerpt(String);

impl Excerpt {
    /// The most characters of the place itself. With what is around it, an excerpt is a little longer.
    pub const MAX_CHARS: usize = 160;

    /// The stretch `place` of a text, with what is beside it on its line.
    pub(super) fn around(text: &str, place: &Range<usize>) -> Self {
        let part = |range: Range<usize>| text.get(range).unwrap_or_default();
        let before = part(0..place.start).rsplit(LINE_ENDS).next();
        let after = part(place.end..text.len()).split(LINE_ENDS).next();
        let (before, after) = (before.unwrap_or_default(), after.unwrap_or_default());

        let mut excerpt = String::new();
        let start = last_chars(before, AROUND);
        if start.len() < before.len() {
            excerpt.push(CUT);
        }
        excerpt.push_str(start);
        let inside = part(place.clone());
        let shown = first_chars(inside, Self::MAX_CHARS);
        excerpt.push_str(shown);
        if shown.len() < inside.len() {
            excerpt.push(CUT);
            return Self(excerpt);
        }
        let end = first_chars(after, AROUND);
        excerpt.push_str(end);
        if end.len() < after.len() {
            excerpt.push(CUT);
        }
        Self(excerpt)
    }

    /// A line, or its beginning.
    pub(super) fn of_line(line: &str) -> Self {
        Self::around(line, &(0..line.len()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Excerpt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A stretch of a page just as it is written there, for somebody to send it back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Written {
    Whole(String),
    /// The beginning of one that is too long to be quoted.
    Beginning(Excerpt),
}

impl Written {
    /// The most characters that are quoted.
    pub const MAX_CHARS: usize = 4_000;

    pub(crate) fn of(stretch: &str) -> Self {
        match first_chars(stretch, Self::MAX_CHARS).len() == stretch.len() {
            true => Self::Whole(stretch.to_owned()),
            false => Self::Beginning(Excerpt::of_line(stretch)),
        }
    }
}

/// Between two marks, as white space at its ends counts too.
impl fmt::Display for Written {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Whole(text) => {
                write!(
                    f,
                    "Send all that is between these two marks instead, to the letter:\n<<<\n{text}\n>>>"
                )?;
                match with_numbers(text) {
                    None => Ok(()),
                    Some(numbers) => write!(
                        f,
                        "\nIt has characters that look like a space or like nothing. Send them as they are, or name a \
                         shorter piece without them. This is where they are, each by its number:\n{numbers}"
                    ),
                }
            }
            Self::Beginning(excerpt) => write!(
                f,
                "Copy it from the page to the letter, or name a shorter piece. It begins with:\n{excerpt}"
            ),
        }
    }
}

/// A text with a number for each character that whoever copies it takes for a space or does not see. `None` if there
/// is none.
fn with_numbers(text: &str) -> Option<String> {
    let is_plain = |c: char| {
        matches!(c, ' ' | '\n') || !(c.is_whitespace() || c.is_control() || shows_nothing(c))
    };
    let number = |c: char| match is_plain(c) {
        true => c.to_string(),
        false => format!("[U+{:04X}]", u32::from(c)),
    };
    (!text.chars().all(is_plain)).then(|| text.chars().map(number).collect())
}

fn first_chars(text: &str, count: usize) -> &str {
    let end = text.char_indices().nth(count).map_or(text.len(), |it| it.0);
    text.get(..end).unwrap_or_default()
}

fn last_chars(text: &str, count: usize) -> &str {
    let last = count.checked_sub(1);
    let start = last.and_then(|last| text.char_indices().rev().nth(last));
    text.get(start.map_or(0, |it| it.0)..).unwrap_or_default()
}

/// The lines of a text that are most like `words`, the best first. None of them, if nothing is like them.
///
/// What they have in common is counted in groups of three letters, so a letter that is wrong, a word that is
/// missing and another order of words cost little. Of a very long page only the beginning is looked at.
pub(super) fn closest(text: &str, words: &str) -> Vec<Excerpt> {
    const SEARCHED: usize = 1 << 20;

    let wanted = Groups::of(words);
    let searched = text.get(..text.floor_char_boundary(SEARCHED));
    let mut best: Vec<Alike> = Vec::new();
    let mut start = 0;
    for line in searched.unwrap_or_default().split(LINE_ENDS) {
        if let Some(Alike { groups, place }) = wanted.best_in(line) {
            let place = start + place.start..start + place.end;
            best.push(Alike { groups, place });
            // Of two that are as good, the first one stays the first.
            best.sort_by_key(|alike| std::cmp::Reverse(alike.groups));
            best.truncate(SHOWN);
        }
        start += line.len() + 1;
    }
    let most = best.first().map_or(0, |alike| alike.groups);
    let is_like =
        |alike: &Alike| 4 * alike.groups >= wanted.reachable() && 2 * alike.groups >= most;
    let best = best.iter().filter(|alike| is_like(alike));
    best.map(|alike| Excerpt::around(text, &alike.place))
        .collect()
}

/// A stretch of a text, and how many groups of letters it has of those that are wanted.
struct Alike {
    groups: usize,
    place: Range<usize>,
}

/// The groups of three letters that words consist of, each with a number.
struct Groups(HashMap<[char; 3], usize>);

impl Groups {
    /// The most letters of the words that are looked at.
    const LETTERS: usize = 2_000;

    /// How many groups are in a stretch as long as an excerpt can be.
    const IN_EXCERPT: usize = Excerpt::MAX_CHARS - 2;

    fn of(words: &str) -> Self {
        let letters: Vec<char> = folded(words)
            .chars()
            .map(lower)
            .take(Self::LETTERS)
            .collect();
        let mut groups = HashMap::new();
        for group in letters.array_windows::<3>() {
            let next = groups.len();
            groups.entry(*group).or_insert(next);
        }
        Self(groups)
    }

    /// How many of them an excerpt can have.
    fn reachable(&self) -> usize {
        self.0.len().min(Self::IN_EXCERPT)
    }

    /// The stretch of a line, as long as an excerpt can be, that has the most of them.
    fn best_in(&self, line: &str) -> Option<Alike> {
        let signs = Atoms::of(line).filter_map(|atom| Some((lower(atom.shown?), atom.source)));
        let (letters, places): (Vec<char>, Vec<Range<usize>>) = signs.unzip();
        let groups = letters.array_windows::<3>();
        let groups: Vec<Option<usize>> = groups.map(|group| self.0.get(group).copied()).collect();

        // How often each is in the stretch that ends here.
        let mut inside: HashMap<usize, usize> = HashMap::new();
        let mut best = (0, 0);
        for (end, group) in groups.iter().enumerate() {
            if let Some(group) = group {
                *inside.entry(*group).or_default() += 1;
            }
            let gone = end.checked_sub(Self::IN_EXCERPT);
            if let Some(Some(group)) = gone.and_then(|gone| groups.get(gone)) {
                leave(&mut inside, *group);
            }
            if inside.len() > best.0 {
                best = (inside.len(), end);
            }
        }
        let (count, end) = best;
        let from = (end + 1).saturating_sub(Self::IN_EXCERPT);
        let first = (from..=end).find(|at| groups.get(*at).is_some_and(Option::is_some))?;
        Some(Alike {
            groups: count,
            place: places.get(first)?.start..places.get(end + 2)?.end,
        })
    }
}

fn leave(inside: &mut HashMap<usize, usize>, group: usize) {
    if let Some(count) = inside.get_mut(&group) {
        *count -= 1;
        if *count == 0 {
            inside.remove(&group);
        }
    }
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

#[cfg(test)]
#[path = "excerpt_tests.rs"]
mod tests;
