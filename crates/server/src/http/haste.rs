//! How fast somebody has to take an answer that keeps something from others.
//!
//! An answer that nobody reads stays in memory, and one that is read a byte at a time does so for as long as its reader
//! likes. Whoever is signed in may be slow. A visitor may be anybody, and there is little room for all of them together.
//! So whatever holds a part of that room is a [`Hurry`] of its connection as well, and for as long as there is one the
//! connection has to move at [`LEAST_SPEED`](zettel_db::files::LEAST_SPEED), or it is closed. An export is one of
//! the few that run on a server at a time, so whoever takes one has to hurry as well, signed in or not.
//!
//! A file is not in memory. It has one of a few places, and a browser takes the pictures of a page on as many
//! connections as it gets places, each of which then has a part of the line. So for files it is all that somebody takes
//! at the same time that has to be so fast (`Together`), and not each connection.

use std::convert::Infallible;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use axum::extract::FromRequestParts;
use axum::http::request::Parts;

use super::speed::{Pace, WINDOW};

/// How many bytes somebody has taken on all their connections that have to hurry for a file. Clones share it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Together(Arc<AtomicUsize>);

impl From<Arc<AtomicUsize>> for Together {
    fn from(taken: Arc<AtomicUsize>) -> Self {
        Self(taken)
    }
}

impl Together {
    /// Counts so many more, and says how many that makes. It may begin anew at nothing: only what is between two of
    /// these numbers is used.
    fn add(&self, bytes: usize) -> usize {
        let before = self.0.fetch_add(bytes, Ordering::Relaxed);
        before.wrapping_add(bytes)
    }

    fn is(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

/// The answers of one connection that cannot wait.
#[derive(Debug, Default)]
struct Urgent {
    /// Those for which this connection has to be fast enough by itself.
    alone: usize,
    /// For each of those for which it is enough that all connections of somebody are: what all of them have taken.
    with_others: Vec<Together>,
}

/// What has to be fast enough.
enum Measured {
    Nothing,
    Connection,
    All(Together),
}

/// What a [`Hurry`] counts as.
#[derive(Debug)]
enum Counted {
    Alone,
    With(Together),
}

/// The answers of one connection that cannot wait. Every request has that of its connection with it; clones share it.
#[derive(Debug, Clone, Default)]
pub struct Haste(Arc<Mutex<Urgent>>);

impl Haste {
    /// For an answer that keeps something from others until this is dropped.
    #[must_use]
    pub fn hurry(&self) -> Hurry {
        self.urgent().alone += 1;
        Hurry(self.clone(), Counted::Alone)
    }

    /// For a file. `together` is what whoever asked for it takes on all their connections.
    #[must_use]
    pub(crate) fn hurry_with(&self, together: &Together) -> Hurry {
        self.urgent().with_others.push(together.clone());
        Hurry(self.clone(), Counted::With(together.clone()))
    }

    /// Nothing that holds the lock can leave it half changed, so a panic does not spoil it.
    fn urgent(&self) -> MutexGuard<'_, Urgent> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// An answer in memory is never counted with others, whatever else is on the connection.
    fn measured(&self) -> Measured {
        let urgent = self.urgent();
        if urgent.alone > 0 {
            return Measured::Connection;
        }
        let together = urgent.with_others.last().cloned();
        together.map_or(Measured::Nothing, Measured::All)
    }
}

impl<S: Sync> FromRequestParts<S> for Haste {
    type Rejection = Infallible;

    /// That of the connection that the request came on. One without a connection, as from inside the server
    /// or in a test, has one that nothing measures.
    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(parts.extensions.get().cloned().unwrap_or_default())
    }
}

/// For as long as it is there the connection has to move. Dropped, it counts no more: nothing else ends it.
#[derive(Debug)]
pub struct Hurry(Haste, Counted);

impl Drop for Hurry {
    fn drop(&mut self) {
        let Self(haste, counted) = self;
        let mut urgent = haste.urgent();
        match counted {
            Counted::Alone => urgent.alone = urgent.alone.saturating_sub(1),
            Counted::With(together) => {
                let others = &mut urgent.with_others;
                if let Some(own) = others.iter().position(|other| other.is(together)) {
                    others.swap_remove(own);
                }
            }
        }
    }
}

/// How fast the other end of one connection takes what it is sent.
#[derive(Debug)]
pub struct Taking {
    haste: Haste,
    window: Duration,
    pace: Pace,
    /// How much all connections had taken when this one looked the last time.
    seen: Option<(Together, usize)>,
}

impl Taking {
    /// How often it is looked at, as for a file that comes in.
    pub const WINDOW: Duration = WINDOW;

    /// It is looked at whenever the server has waited for `window` in all. Time in which it does not wait does not count.
    #[must_use]
    pub fn new(window: Duration) -> Self {
        Self {
            haste: Haste::default(),
            window,
            pace: Pace::new(window),
            seen: None,
        }
    }

    /// For the requests of the connection.
    #[must_use]
    pub fn haste(&self) -> Haste {
        self.haste.clone()
    }

    /// Notes that the server has waited for so long, and that so many bytes were taken then. `false` if that is too slow.
    pub fn is_fast_enough(&mut self, waited: Duration, bytes: usize) -> bool {
        let came = match self.haste.measured() {
            Measured::Nothing => {
                self.pace = Pace::new(self.window);
                self.seen = None;
                return true;
            }
            Measured::Connection => {
                self.seen = None;
                bytes
            }
            Measured::All(together) => self.of_all(together, bytes),
        };
        self.pace.note(waited, came).is_ok()
    }

    /// What all connections have taken since this one looked the last time, with `bytes` of its own.
    fn of_all(&mut self, together: Together, bytes: usize) -> usize {
        let now = together.add(bytes);
        let before = match &self.seen {
            Some((same, before)) if same.is(&together) => *before,
            Some(_) | None => now.wrapping_sub(bytes),
        };
        self.seen = Some((together, now));
        now.wrapping_sub(before)
    }

    /// How long the server can go on waiting until it has to look. `None`: nobody has to hurry.
    #[must_use]
    pub fn look_in(&self) -> Option<Duration> {
        match self.haste.measured() {
            Measured::Nothing => None,
            Measured::Connection | Measured::All(_) => Some(self.pace.look_in()),
        }
    }
}

#[cfg(test)]
mod tests {
    use zettel_db::files::LEAST_SPEED;

    use super::*;

    const WINDOW: Duration = Duration::from_secs(60);
    const SECOND: Duration = Duration::from_secs(1);

    fn least() -> usize {
        usize::try_from(LEAST_SPEED).unwrap()
    }

    /// So many connections, each of which takes so many bytes in every second that the server waits for it. How many
    /// of them are open after ten minutes.
    fn still_open(count: usize, bytes: usize, hurry: impl Fn(&Haste) -> Hurry) -> usize {
        let connection = || {
            let taking = Taking::new(WINDOW);
            let hurry = hurry(&taking.haste());
            (taking, hurry)
        };
        let mut open: Vec<_> = (0..count).map(|_| connection()).collect();
        for _ in 0..600 {
            open.retain_mut(|(taking, _)| taking.is_fast_enough(SECOND, bytes));
        }
        open.len()
    }

    /// A browser takes several pictures at once, and each has a part of the line.
    #[test]
    fn the_files_of_somebody_have_to_be_fast_enough_together() {
        let together = Together::default();
        let with_the_others = |haste: &Haste| haste.hurry_with(&together);
        assert_eq!(still_open(6, least() / 4, with_the_others), 6);
        // The line is too slow. When the first are closed, the others have even less.
        assert_eq!(still_open(6, least() / 8, with_the_others), 0);
        assert_eq!(still_open(1, least(), with_the_others), 1);
        assert_eq!(still_open(1, least() - 1, with_the_others), 0);
    }

    #[test]
    fn an_answer_in_memory_has_to_be_fast_enough_by_itself() {
        assert_eq!(still_open(6, least() / 4, Haste::hurry), 0);
        assert_eq!(still_open(6, least(), Haste::hurry), 6);

        // Also on a connection that has a file as well, while another one of theirs is fast.
        let together = Together::default();
        let (mut fast, mut slow) = (Taking::new(WINDOW), Taking::new(WINDOW));
        let _files = (
            fast.haste().hurry_with(&together),
            slow.haste().hurry_with(&together),
        );
        let answer = slow.haste().hurry();
        for second in 1..=60 {
            assert!(fast.is_fast_enough(SECOND, 10 * least()));
            assert_eq!(slow.is_fast_enough(SECOND, 0), second < 60, "{second}");
        }
        // On one that has only a file, what the other one takes is enough.
        drop(answer);
        let mut slow = Taking::new(WINDOW);
        let _file = slow.haste().hurry_with(&together);
        for _ in 0..600 {
            assert!(fast.is_fast_enough(SECOND, 10 * least()));
            assert!(slow.is_fast_enough(SECOND, 0));
        }
    }

    #[test]
    fn what_somebody_else_takes_does_not_count() {
        let (ours, theirs) = (Together::default(), Together::default());
        let (mut fast, mut slow) = (Taking::new(WINDOW), Taking::new(WINDOW));
        let _files = (
            fast.haste().hurry_with(&theirs),
            slow.haste().hurry_with(&ours),
        );
        for second in 1..=60 {
            assert!(fast.is_fast_enough(SECOND, 10 * least()));
            assert_eq!(slow.is_fast_enough(SECOND, 0), second < 60, "{second}");
        }
    }

    #[test]
    fn nobody_has_to_hurry_when_the_last_one_is_gone() {
        let together = Together::default();
        let mut taking = Taking::new(WINDOW);
        let haste = taking.haste();
        let hurries = [haste.hurry(), haste.hurry_with(&together), haste.hurry()];
        assert!(taking.is_fast_enough(WINDOW - SECOND, 0));
        for hurry in hurries {
            assert!(taking.look_in().is_some());
            drop(hurry);
        }
        assert!(taking.look_in().is_none());
        assert!(taking.is_fast_enough(WINDOW, 0));
        // What it waited for before does not count for the next one.
        let _hurry = haste.hurry_with(&together);
        assert!(taking.is_fast_enough(WINDOW - SECOND, 0));
        assert!(!taking.is_fast_enough(SECOND, 0));
    }
}
