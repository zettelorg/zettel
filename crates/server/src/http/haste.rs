//! How fast somebody has to take an answer that keeps something from others.
//!
//! An answer that nobody reads stays in memory, and one that is read a byte at a time does so for as long as its reader
//! likes. Whoever is signed in may be slow. A visitor may be anybody, and there is little room for all of them together.
//! So whatever holds a part of that room is a [`Hurry`] of its connection as well, and for as long as there is one the
//! connection has to move at [`LEAST_SPEED`](zettel_db::files::LEAST_SPEED), or it is closed.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::speed::{Patience, Speed};

/// How many answers of one connection cannot wait. Every request has that of its connection with it; clones share it.
#[derive(Debug, Clone, Default)]
pub struct Haste(Arc<AtomicUsize>);

impl Haste {
    /// For an answer that keeps something from others until this is dropped.
    #[must_use]
    pub fn hurry(&self) -> Hurry {
        self.0.fetch_add(1, Ordering::Relaxed);
        Hurry(self.clone())
    }

    fn is_on(&self) -> bool {
        self.0.load(Ordering::Relaxed) > 0
    }
}

/// For as long as it is there the connection has to move.
#[derive(Debug)]
pub struct Hurry(Haste);

impl Drop for Hurry {
    fn drop(&mut self) {
        self.0.0.fetch_sub(1, Ordering::Relaxed);
    }
}

/// How fast the other end of one connection takes what it is sent.
#[derive(Debug)]
pub struct Taking {
    haste: Haste,
    window: Duration,
    speed: Speed,
}

impl Taking {
    /// It is looked at whenever the server has waited for `window` in all. Time in which it does not wait does not count.
    #[must_use]
    pub fn new(window: Duration) -> Self {
        Self {
            haste: Haste::default(),
            window,
            speed: Self::from_now(window),
        }
    }

    fn from_now(window: Duration) -> Speed {
        Speed::new(Patience {
            silence: window,
            window,
        })
    }

    /// For the requests of the connection.
    #[must_use]
    pub fn haste(&self) -> Haste {
        self.haste.clone()
    }

    /// Notes that the server has waited for so long, and that so many bytes were taken then. `false` if that is too slow.
    pub fn is_fast_enough(&mut self, waited: Duration, bytes: usize) -> bool {
        if !self.haste.is_on() {
            self.speed = Self::from_now(self.window);
            return true;
        }
        self.speed.note(waited, bytes).is_ok()
    }

    /// How long the server can go on waiting until it has to look. `None`: nobody has to hurry.
    #[must_use]
    pub fn look_in(&self) -> Option<Duration> {
        self.haste.is_on().then(|| self.speed.look_in())
    }
}
