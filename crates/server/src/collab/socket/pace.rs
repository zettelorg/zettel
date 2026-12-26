//! How long the socket of a page waits for its client.

use std::time::Duration;

use crate::http::Pace;
use crate::http::buckets::Rate;

/// The least that a client reads of something large, in bytes per second.
const SLOWEST: usize = 16 << 10;

#[derive(Debug, Clone, Copy)]
pub(in crate::collab) struct PagePace {
    pub(in crate::collab) open: Pace,
    /// How long a browser has for its first frame.
    pub(in crate::collab) first_frame: Duration,
    /// How long a client may take to read a message, and longer for a large one.
    pub(in crate::collab) stalled: Duration,
}

impl Default for PagePace {
    fn default() -> Self {
        Self {
            open: Pace::default(),
            first_frame: Duration::from_secs(10),
            stalled: Duration::from_secs(30),
        }
    }
}

impl PagePace {
    pub(super) fn for_reading(self, bytes: usize) -> Duration {
        self.stalled + Duration::from_secs((bytes / SLOWEST) as u64)
    }
}

/// How often one socket may say where somebody is on the page. An editor does so when they move, a few times a
/// second. Whoever says it more often waits, and nothing is left out.
pub(super) const CURSORS: Rate = Rate {
    size: 100,
    refill: Duration::from_millis(20),
};
