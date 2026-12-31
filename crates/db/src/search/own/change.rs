//! What an index lacks of a page that somebody has changed, and since when.

use std::time::Duration;

use tokio::time::Instant;
use zettel_collab::{Generation, LogSeq};

use super::super::Mark;

/// How long a change is remembered. After that a search says that all is there, as it always did, also on a server that is
/// stuck: one whose room cannot store a text for search, or whose keeper has not read what the desk has noted.
pub(super) const KEPT: Duration = Duration::from_mins(1);

/// An entry of the log of a page, in the order in which this server has stored them. Only its own are compared here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Written {
    generation: u32,
    seq: LogSeq,
}

impl Written {
    pub(super) fn new(generation: Generation, seq: LogSeq) -> Self {
        Self {
            generation: generation.get(),
            seq,
        }
    }
}

/// What an index lacks of a page. If that is nothing, there is no such value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Lacks {
    /// It has to read the page after this.
    Reading(Mark),
    /// The text up to this entry has to be stored for search first.
    Text(Written),
    Both(Written, Mark),
}

impl Lacks {
    fn of(text: Option<Written>, reading: Option<Mark>) -> Option<Self> {
        match (text, reading) {
            (Some(text), Some(reading)) => Some(Self::Both(text, reading)),
            (Some(text), None) => Some(Self::Text(text)),
            (None, Some(reading)) => Some(Self::Reading(reading)),
            (None, None) => None,
        }
    }

    fn text(self) -> Option<Written> {
        match self {
            Self::Text(text) | Self::Both(text, _) => Some(text),
            Self::Reading(_) => None,
        }
    }

    fn reading(self) -> Option<Mark> {
        match self {
            Self::Reading(reading) | Self::Both(_, reading) => Some(reading),
            Self::Text(_) => None,
        }
    }

    /// Both of them, the later one of each kind.
    pub(super) fn and(self, more: Self) -> Self {
        let text = self.text().max(more.text());
        Self::of(text, self.reading().max(more.reading())).unwrap_or(self)
    }

    /// The text of the page was stored for search, up to whatever entry, and announced at this mark.
    pub(super) fn has_new_text(self, at: Mark) -> Self {
        match self {
            Self::Reading(_) => self,
            Self::Text(_) | Self::Both(..) => self.and(Self::Reading(at)),
        }
    }

    pub(super) fn is_stored(self, up_to: Written) -> Option<Self> {
        Self::of(self.text().filter(|text| *text > up_to), self.reading())
    }

    pub(super) fn is_read(self, after: Mark) -> Option<Self> {
        Self::of(self.text(), self.reading().filter(|since| *since > after))
    }
}

/// When something was changed for the first time, from which on somebody waits, and for the last time, from which on it
/// is remembered.
#[derive(Debug, Clone, Copy)]
pub(super) struct Times {
    pub(super) first: Instant,
    last: Instant,
}

impl Times {
    pub(super) fn now() -> Self {
        let now = Instant::now();
        Self {
            first: now,
            last: now,
        }
    }

    pub(super) fn and(self, more: Self) -> Self {
        Self {
            first: self.first.min(more.first),
            last: self.last.max(more.last),
        }
    }

    fn is_over(self) -> bool {
        self.last.elapsed() >= KEPT
    }
}

/// One change, or several that are read together.
#[derive(Debug, Clone, Copy)]
pub(super) struct Change {
    pub(super) lacks: Lacks,
    pub(super) times: Times,
}

impl Change {
    pub(super) fn now(lacks: Lacks) -> Self {
        Self {
            lacks,
            times: Times::now(),
        }
    }

    pub(super) fn and(self, more: Self) -> Self {
        Self {
            lacks: self.lacks.and(more.lacks),
            times: self.times.and(more.times),
        }
    }

    pub(super) fn if_new(self) -> Option<Self> {
        (!self.times.is_over()).then_some(self)
    }
}

/// What an author has changed on one page and no index has read. The first of it is apart from what came after it: once
/// that is read, those who wait count from the next one. If all were one, somebody who never stops would never be
/// waited for again.
#[derive(Debug, Clone, Copy)]
pub(super) struct Changed {
    pub(super) first: Change,
    pub(super) later: Option<Change>,
}

impl From<Change> for Changed {
    fn from(first: Change) -> Self {
        Self { first, later: None }
    }
}

impl Changed {
    pub(super) fn add(&mut self, more: Change) {
        self.later = Some(self.later.map_or(more, |later| later.and(more)));
    }

    /// What `left` leaves of it.
    pub(super) fn left(self, left: impl Fn(Change) -> Option<Change>) -> Option<Self> {
        match (left(self.first), self.later.and_then(left)) {
            (Some(first), later) => Some(Self { first, later }),
            (None, Some(first)) => Some(first.into()),
            (None, None) => None,
        }
    }

    pub(super) fn if_new(self) -> Option<Self> {
        self.left(Change::if_new)
    }
}

/// Whether an author has changed more than is remembered by name.
#[derive(Debug, Clone, Copy, Default)]
pub(super) enum Besides {
    #[default]
    Nothing,
    /// An index that is compared after this has them, or its keeper says that it lacks them.
    Pages { since: Mark, times: Times },
    /// There are texts among them that were not stored for search. No comparison finds these, and nobody knows when one
    /// would. They are forgotten after a while, as everything is.
    Texts { times: Times },
}

impl Besides {
    pub(super) fn times(self) -> Option<Times> {
        match self {
            Self::Nothing => None,
            Self::Pages { times, .. } | Self::Texts { times } => Some(times),
        }
    }

    pub(super) fn and(self, Change { lacks, times }: Change) -> Self {
        let times = self.times().map_or(times, |it| it.and(times));
        match (self, lacks) {
            (Self::Nothing, Lacks::Reading(since)) => Self::Pages { since, times },
            (Self::Pages { since, .. }, Lacks::Reading(more)) => Self::Pages {
                since: since.max(more),
                times,
            },
            (Self::Texts { .. }, Lacks::Reading(_))
            | (
                Self::Nothing | Self::Pages { .. } | Self::Texts { .. },
                Lacks::Text(_) | Lacks::Both(..),
            ) => Self::Texts { times },
        }
    }

    pub(super) fn is_compared(self, after: Mark) -> Self {
        match self {
            Self::Pages { since, .. } if since <= after => Self::Nothing,
            Self::Nothing | Self::Pages { .. } | Self::Texts { .. } => self,
        }
    }

    pub(super) fn if_new(self) -> Self {
        match self.times() {
            Some(times) if times.is_over() => Self::Nothing,
            Some(_) | None => self,
        }
    }
}
