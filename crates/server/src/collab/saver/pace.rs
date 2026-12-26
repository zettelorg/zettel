//! How soon one save may follow another that is still on its way.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Between the starts of two saves. With the shorter one, two or three run at a time on a disk that needs
/// 50 ms; a slower one gets fewer and larger ones.
const SHORTEST: Duration = Duration::from_millis(20);
const LONGEST: Duration = Duration::from_millis(100);
/// How many saves are looked at to tell how long one takes.
const REMEMBERED: usize = 20;

#[derive(Debug, Default)]
pub(super) struct Pace {
    started: Option<Instant>,
    took: VecDeque<Duration>,
}

impl Pace {
    pub(super) fn start(&mut self, now: Instant) {
        self.started = Some(now);
    }

    /// Counts how long a save took.
    pub(super) fn end(&mut self, took: Duration) {
        if self.took.len() == REMEMBERED {
            self.took.pop_front();
        }
        self.took.push_back(took);
    }

    /// The next save may start then, though this one has not ended.
    pub(super) fn next(&self) -> Option<Instant> {
        self.started.map(|started| started + self.gap())
    }

    /// Half of what a save usually takes, so that two or three run at the same time.
    fn gap(&self) -> Duration {
        let mut took: Vec<_> = self.took.iter().copied().collect();
        took.sort_unstable();
        let usual = took.get(took.len() / 2).copied().unwrap_or_default();
        (usual / 2).clamp(SHORTEST, LONGEST)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn ms(number: u64) -> Duration {
        Duration::from_millis(number)
    }

    #[test]
    fn the_first_save_waits_for_nothing_and_the_next_for_20_ms() {
        let mut pace = Pace::default();
        assert_eq!(pace.next(), None);
        let now = Instant::now();
        pace.start(now);
        assert_eq!(pace.next(), Some(now + ms(20)));
    }

    #[test]
    fn a_slow_disk_gets_fewer_saves_and_one_slow_save_changes_nothing() {
        let mut pace = Pace::default();
        let now = Instant::now();
        pace.start(now);
        for (took, times, gap) in [(5, 20, 20), (3_000, 9, 20), (120, 20, 60), (900, 20, 100)] {
            (0..times).for_each(|_| pace.end(ms(took)));
            assert_eq!(
                pace.next(),
                Some(now + ms(gap)),
                "after {times} of {took} ms"
            );
        }
        assert_eq!(pace.took.len(), REMEMBERED);
    }
}
