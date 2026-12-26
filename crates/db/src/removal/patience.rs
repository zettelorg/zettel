//! How much of something to remove in one step, and when to try again what could not be removed.
//!
//! The server remembers it only while it runs: after a restart everything is tried at once.

use std::collections::HashMap;
use std::hash::Hash;
use std::time::{Duration, Instant};

/// How many pages go in one step at most. What is on them goes along.
const PAGES: i64 = 200;

/// How many other rows go in one step.
const ROWS: i64 = 2000;

/// With each of these a step has a quarter of what it had. With the last one it is a single page, or a single
/// row of what is on it, which cannot be less.
const SMALLEST: u32 = 5;

/// A step that takes longer is too large: nobody should wait for the disk that long, and a statement that takes
/// 30 s is given up.
const SLOW: Duration = Duration::from_secs(2);

/// After so many steps that took less than this, there can be more in one again.
const QUICK: (u32, Duration) = (10, Duration::from_millis(200));

/// The pause after the first failure. Each one after it is twice as long as the one before.
pub(super) const FIRST_PAUSE: Duration = Duration::from_secs(60);

const LONGEST_PAUSE: Duration = Duration::from_secs(60 * 60);

/// How much goes in one step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(super) struct Size {
    quartered: u32,
    /// How many quick steps there were since it was changed.
    quick: u32,
}

impl Size {
    pub(super) fn pages(self) -> i64 {
        (PAGES >> (2 * self.quartered)).max(1)
    }

    pub(super) fn rows(self) -> i64 {
        (ROWS >> (2 * self.quartered)).max(1)
    }

    /// `None` if it cannot be less.
    pub(super) fn less(self) -> Option<Self> {
        (self.quartered < SMALLEST).then_some(Self {
            quartered: self.quartered + 1,
            quick: 0,
        })
    }

    /// The size of the next step, when one took so long.
    pub(super) fn after(self, took: Duration) -> Self {
        let (often, at_most) = QUICK;
        if took > SLOW {
            return self.less().unwrap_or(self);
        }
        let quick = if took < at_most { self.quick + 1 } else { 0 };
        if quick < often {
            return Self { quick, ..self };
        }
        Self {
            quartered: self.quartered.saturating_sub(1),
            quick: 0,
        }
    }
}

/// What could not be removed.
#[derive(Debug, Clone, Copy)]
struct Failed {
    times: u32,
    until: Instant,
    /// Of the step that failed.
    size: Size,
}

/// What is left alone for a while, so that the others get their turn.
#[derive(Debug)]
pub(super) struct Waiting<T> {
    first_pause: Duration,
    failed: HashMap<T, Failed>,
}

impl<T: Copy + Eq + Hash> Waiting<T> {
    pub(super) fn new(first_pause: Duration) -> Self {
        Self {
            first_pause,
            failed: HashMap::new(),
        }
    }

    /// The first of `all` that is not left alone now, and how much of it to take at first.
    pub(super) fn next(&mut self, all: &[T], now: Instant) -> Option<(T, Size)> {
        self.failed.retain(|what, _| all.contains(what));
        all.iter().find_map(|what| match self.failed.get(what) {
            None => Some((*what, Size::default())),
            Some(failed) => (failed.until <= now).then_some((*what, failed.size)),
        })
    }

    /// Returns for how long it is left alone.
    pub(super) fn failed(&mut self, what: T, size: Size, now: Instant) -> Duration {
        let before = self.failed.get(&what).map_or(0, |failed| failed.times);
        let longer = 2_u32.saturating_pow(before);
        let pause = self.first_pause.saturating_mul(longer).min(LONGEST_PAUSE);
        let failed = Failed {
            times: before + 1,
            until: now + pause,
            size,
        };
        self.failed.insert(what, failed);
        pause
    }

    pub(super) fn removed(&mut self, what: T) {
        self.failed.remove(&what);
    }

    /// In how long there is one to try again. `None` if nothing has failed.
    pub(super) fn again(&self, now: Instant) -> Option<Duration> {
        let next = self.failed.values().map(|failed| failed.until).min()?;
        Some(next.saturating_duration_since(now))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MOMENT: Duration = Duration::from_millis(1);

    #[test]
    fn a_step_gets_smaller_down_to_one_page_and_one_row() {
        let mut size = Size::default();
        assert_eq!((size.pages(), size.rows()), (200, 2000));
        let mut sizes = Vec::new();
        while let Some(less) = size.less() {
            assert_eq!(size.after(SLOW + MOMENT), less);
            size = less;
            sizes.push((size.pages(), size.rows()));
        }
        assert_eq!(sizes, [(50, 500), (12, 125), (3, 31), (1, 7), (1, 1)]);
        assert_eq!(size.after(SLOW + MOMENT), size);
    }

    #[test]
    fn it_gets_larger_again_after_some_quick_ones_in_a_row() {
        let small = Size::default().less().and_then(Size::less).unwrap();
        let mut size = small;
        for _ in 0..9 {
            size = size.after(MOMENT);
        }
        assert_eq!(size.pages(), small.pages());
        assert_eq!(size.after(MOMENT).pages(), 50);
        // One that was not quick begins the count anew.
        let mut size = size.after(SLOW);
        for _ in 0..9 {
            size = size.after(MOMENT);
        }
        assert_eq!(size.pages(), small.pages());
        assert_eq!(Size::default().after(MOMENT).pages(), 200);
    }

    #[test]
    fn what_has_failed_waits_longer_each_time_and_keeps_nobody_waiting() {
        let mut waiting = Waiting::new(FIRST_PAUSE);
        let (mut now, all) = (Instant::now(), ['a', 'b']);
        assert_eq!(waiting.again(now), None);
        let small = Size::default().less().unwrap();
        let mut pauses = Vec::new();
        for _ in 0..8 {
            assert_eq!(waiting.next(&all, now).map(|(what, _)| what), Some('a'));
            let pause = waiting.failed('a', small, now);
            assert_eq!(waiting.next(&all, now), Some(('b', Size::default())));
            assert_eq!(waiting.next(&['a'], now), None);
            assert_eq!(waiting.again(now), Some(pause));
            now += pause;
            assert_eq!(waiting.next(&all, now), Some(('a', small)));
            pauses.push(pause.as_secs() / 60);
        }
        assert_eq!(pauses, [1, 2, 4, 8, 16, 32, 60, 60]);
        waiting.removed('a');
        assert_eq!(waiting.next(&all, now), Some(('a', Size::default())));
        assert_eq!(waiting.again(now), None);
    }

    /// It went with something else, such as a tree of pages with its workspace.
    #[test]
    fn what_is_gone_is_forgotten() {
        let mut waiting = Waiting::new(FIRST_PAUSE);
        let now = Instant::now();
        waiting.failed('a', Size::default(), now);
        assert_eq!(waiting.next(&['b'], now), Some(('b', Size::default())));
        assert_eq!(waiting.again(now), None);
    }
}
