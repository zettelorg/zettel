//! Sending a change once more that the server could not make for a moment, or cannot say of whether it was made.
//!
//! A model that hears of such a thing calls again, and then a page is there twice. The server knows better: every
//! change of a tool has a name ([`ChangeKey`](zettel_api::ChangeKey)), and one with the same name is made once,
//! however often the request for it arrives. So the same request goes out again from here, until somebody knows what
//! became of it or the time is up.

use std::time::Duration;

use tokio::time::{Instant, sleep, timeout_at};

use crate::failure::Failure;

/// The longest that a call of a tool takes from its first try to its last. Whoever waits for the answer has to have a
/// little more patience.
pub const MOST_TIME: Duration = Duration::from_secs(33);

/// How long to wait before each new try.
const PAUSES: [Duration; 5] = [
    Duration::from_millis(250),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
    Duration::from_secs(8),
];

/// What to do after a try.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    Again,
    /// What it came to is settled, or there is no time left.
    Answer,
}

/// The tries of one change.
#[derive(Debug)]
pub(crate) struct Tries {
    end: Instant,
    pauses: std::array::IntoIter<Duration, { PAUSES.len() }>,
}

impl Tries {
    /// Before the first one.
    pub(crate) fn begin() -> Self {
        Self {
            end: Instant::now() + MOST_TIME,
            pauses: PAUSES.into_iter(),
        }
    }

    /// Waits until it is time for the next try, if there is to be one after this failure.
    pub(crate) async fn after(&mut self, failure: &Failure) -> Then {
        if !failure.is_unsettled() {
            return Then::Answer;
        }
        match self.pauses.next() {
            Some(pause) if Instant::now() + pause < self.end => {
                sleep(pause).await;
                Then::Again
            }
            Some(_) | None => Then::Answer,
        }
    }

    /// A new try, which ends with the time that there is. Then nobody knows what became of the change: this very try
    /// may have been about to make it.
    pub(crate) async fn in_time<T>(
        &self,
        again: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        timeout_at(self.end, again)
            .await
            .unwrap_or_else(|_elapsed| Err(Failure::outcome_unknown()))
    }
}

#[cfg(test)]
#[path = "repeat_tests.rs"]
mod tests;
