//! Looking for words in a text: as they are, and then leniently.

use std::cell::OnceCell;
use std::fmt::Write as _;
use std::iter;
use std::ops::Range;

use super::excerpt::{Excerpt, SHOWN, closest};
use super::fold::{Folded, folded};

/// How words were compared with a text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Likeness {
    /// To the letter.
    Exact,
    /// Whatever the [module's documentation](super) says of how they are written counts for nothing.
    Lenient,
}

/// Why no place was taken for the one that somebody named by its words. It says what the words do, as in "piece 2
/// occurs 3 times in the page".
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NotOne {
    #[error("has no text to look for")]
    Empty,
    #[error(
        "is nowhere in the page, with other escapes, quotes and spaces neither{}",
        listed(". What is there and most like it", closest)
    )]
    Nowhere {
        /// Up to three lines of the page, the one that is most like the words first. There is none if nothing on
        /// the page is like them.
        closest: Vec<Excerpt>,
    },
    #[error(
        "{}{}",
        several_times(*found, *how),
        listed(". It is there in", places)
    )]
    Several {
        found: usize,
        how: Likeness,
        /// The first few of them, with a little around each.
        places: Vec<Excerpt>,
    },
}

/// What to do about it, too. More words help only if they are written as the page has them.
fn several_times(found: usize, how: Likeness) -> String {
    match how {
        Likeness::Exact => format!(
            "occurs {found} times in the page, and has to name one place: write more of what is around it"
        ),
        Likeness::Lenient => format!(
            "is not in the page as it is written, but {found} times with other escapes, quotes or spaces: copy it \
             from the page to the letter, with more of what is around it where it has to name one place"
        ),
    }
}

/// Each on a line of its own, so that nothing stands around it that could be taken for a part of it.
fn listed(what: &str, excerpts: &[Excerpt]) -> String {
    let mut list = String::new();
    for (index, excerpt) in excerpts.iter().enumerate() {
        if index == 0 {
            list.push_str(what);
            list.push(':');
        }
        // A `String` takes whatever is written to it.
        let _ = write!(list, "\n{excerpt}");
    }
    list
}

/// Where words are in a text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Places {
    Nowhere,
    One(Range<usize>),
    Several {
        found: usize,
        /// The first few.
        first: Vec<Range<usize>>,
    },
}

impl Places {
    /// Words without any text are nowhere. Only a place that `counts` is one.
    fn of(words: &str, text: &str, counts: impl Fn(&Range<usize>) -> bool) -> Self {
        if words.is_empty() {
            return Self::Nowhere;
        }
        let place = |at: usize| at..at + words.len();
        let mut places = text
            .match_indices(words)
            .map(|(at, _)| place(at))
            .filter(|place| counts(place));
        let Some(only) = places.next() else {
            return Self::Nowhere;
        };
        // Two can also overlap, such as `aba` in `ababa`. That is a doubt even if the other one does not count.
        let overlapping = || {
            let rest = text.get(only.start..)?;
            let (second, _) = rest.char_indices().nth(1)?;
            let from = only.start + second;
            let next = place(from + text.get(from..)?.find(words)?);
            (next.start < only.end).then_some(next)
        };
        let Some(second) = places.next().or_else(overlapping) else {
            return Self::One(only);
        };
        let mut first = vec![only, second];
        first.extend(places.by_ref().take(SHOWN - first.len()));
        Self::Several {
            found: first.len() + places.count(),
            first,
        }
    }
}

/// A text in which words are looked for. What it takes to do so leniently is made once, and only if somebody does.
#[derive(Debug)]
pub(crate) struct Searched<'a> {
    text: &'a str,
    folded: OnceCell<Folded<'a>>,
}

impl<'a> Searched<'a> {
    pub(crate) fn new(text: &'a str) -> Self {
        Self {
            text,
            folded: OnceCell::new(),
        }
    }

    pub(crate) fn text(&self) -> &'a str {
        self.text
    }

    fn folded(&self) -> &Folded<'a> {
        self.folded.get_or_init(|| Folded::of(self.text))
    }

    pub(crate) fn places(&self, words: &str, how: Likeness) -> Places {
        if how == Likeness::Exact {
            return self.exact_places(words, |_| true);
        }
        let text = self.folded();
        let source = |place: &Range<usize>| text.source_of(place);
        match Places::of(&folded(words), text.shown(), |_| true) {
            Places::Nowhere => Places::Nowhere,
            Places::One(place) => Places::One(source(&place)),
            Places::Several { found, first } => Places::Several {
                found,
                first: first.iter().map(source).collect(),
            },
        }
    }

    /// Where the words are as they are written, of the places that `counts` is for.
    pub(crate) fn exact_places(
        &self,
        words: &str,
        counts: impl Fn(&Range<usize>) -> bool,
    ) -> Places {
        Places::of(words, self.text, counts)
    }

    /// How often words that are at `places`, in their order, are in the rest of the text leniently.
    pub(crate) fn count_beside(&self, words: &str, places: &[Range<usize>]) -> usize {
        let words = folded(words);
        if words.is_empty() {
            return 0;
        }
        let text = self.folded();
        let taken = places.iter().map(|place| text.shown_of(place));
        let end = text.shown().len();
        let (mut start, mut count) = (0, 0);
        for place in taken.chain(iter::once(end..end)) {
            // Two places can be parts of one sign, such as the dots of `...`. Then nothing is between them.
            let between = text.shown().get(start..place.start).unwrap_or_default();
            count += between.matches(&words).count();
            start = place.end;
        }
        count
    }

    /// The one place of the words, which can be read in several ways: as each of them is written before any is
    /// looked for leniently.
    pub(super) fn one(&self, readings: &[String]) -> Result<Range<usize>, NotOne> {
        for how in [Likeness::Exact, Likeness::Lenient] {
            for words in readings {
                match self.places(words, how) {
                    Places::Nowhere => {}
                    Places::One(place) => return Ok(place),
                    Places::Several { found, first } => {
                        return Err(self.several(found, how, &first));
                    }
                }
            }
        }
        let words = readings.first().map(String::as_str);
        Err(self.nowhere(words.unwrap_or_default()))
    }

    pub(crate) fn several(&self, found: usize, how: Likeness, first: &[Range<usize>]) -> NotOne {
        let places = first.iter().map(|at| Excerpt::around(self.text, at));
        NotOne::Several {
            found,
            how,
            places: places.collect(),
        }
    }

    pub(crate) fn nowhere(&self, words: &str) -> NotOne {
        match words.is_empty() {
            true => NotOne::Empty,
            false => NotOne::Nowhere {
                closest: closest(self.text, words),
            },
        }
    }
}

#[cfg(test)]
#[path = "search_tests.rs"]
mod tests;
