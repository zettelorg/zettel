//! What happened, to be read after a failure.

use std::fmt::Display;
use std::sync::{Mutex, PoisonError};
use std::time::Instant;

pub(super) struct Trace {
    began: Instant,
    lines: Mutex<Vec<String>>,
}

impl Default for Trace {
    fn default() -> Self {
        Self {
            began: Instant::now(),
            lines: Mutex::default(),
        }
    }
}

impl Trace {
    pub(super) fn say(&self, line: impl Display) {
        let at = self.began.elapsed();
        let mut lines = self.lines.lock().unwrap_or_else(PoisonError::into_inner);
        lines.push(format!("{at:>10.3?} {line}"));
    }

    pub(super) fn print(&self) {
        for line in self
            .lines
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
        {
            println!("{line}");
        }
    }
}
