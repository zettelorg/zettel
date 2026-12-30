//! Sending a change once more that the server could not make for a moment, or cannot say of whether it was made.
//!
//! A model that hears of such a thing calls again, and then a page is there twice. The server knows better: every
//! change of a tool has a name ([`ChangeKey`](zettel_api::ChangeKey)), and one with the same name is made once,
//! however often the request for it arrives. So the same request goes out again from here, until somebody knows what
//! became of it, the time is up or the server stops.
//!
//! **What a try did, a later one does not undo.** Once nobody knows whether a try has stored the change, no refusal of
//! another one is told as if nothing had happened: see [`Known`]. Whatever is answered comes out of [`Tries::after`].

use std::time::Duration;

use tokio::time::{Instant, sleep, timeout_at};
use tokio_util::sync::CancellationToken;

use crate::failure::{Failure, Said};
use crate::input::Late;
use crate::reply::Reply;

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
#[derive(Debug)]
pub(crate) enum Then {
    Again,
    /// What it came to is settled, or there is no other try. This is for whoever called.
    Answer(Result<Reply, Failure>),
}

/// What is known of a change when a try of it has failed.
#[derive(Debug)]
enum Known {
    /// Every try has said that it stored nothing.
    NothingStored,
    /// One of them ended without anybody knowing, and said this. It stays true whatever a later one is refused for:
    /// that is about the later one. Only that the change is made settles it.
    MayBeStored(Failure),
}

impl Known {
    /// What to say when the last try came to this.
    fn answer(&self, last: Failure) -> Failure {
        match self {
            Self::NothingStored => last,
            Self::MayBeStored(said) => said.clone(),
        }
    }
}

/// The tries of one change.
#[derive(Debug)]
pub(crate) struct Tries<'a> {
    end: Instant,
    pauses: std::array::IntoIter<Duration, { PAUSES.len() }>,
    known: Known,
    late: Late,
    /// A server that stops makes no change any more, and has little time left for its answers.
    stopping: &'a CancellationToken,
}

impl<'a> Tries<'a> {
    /// Before the first one.
    pub(crate) fn begin(late: Late, stopping: &'a CancellationToken) -> Self {
        Self {
            end: Instant::now() + MOST_TIME,
            pauses: PAUSES.into_iter(),
            known: Known::NothingStored,
            late,
            stopping,
        }
    }

    /// Takes what a try came to. Waits until it is time for the next one, if there is to be one.
    pub(crate) async fn after(&mut self, told: Result<Reply, Failure>) -> Then {
        let failure = match told {
            Ok(reply) => return Then::Answer(Ok(reply)),
            Err(failure) => failure,
        };
        let pause = match failure.about_the_change() {
            Said::DoneBefore(reply) => return Then::Answer(Ok(reply)),
            Said::OutcomeUnknown => {
                self.known = Known::MayBeStored(failure.clone());
                match self.late {
                    Late::MayBeMade => self.pauses.next(),
                    // The answer says so. Whoever waited on here would keep a place that other calls of the account need.
                    Late::GoesOn | Late::WaitsForFiles => None,
                }
            }
            Said::NotNow => self.pauses.next(),
            Said::Refused => None,
        };
        if let Some(pause) = pause
            && Instant::now() + pause < self.end
            && self
                .stopping
                .run_until_cancelled(sleep(pause))
                .await
                .is_some()
        {
            return Then::Again;
        }
        Then::Answer(Err(self.known.answer(failure)))
    }

    /// A try, which ends with the time that there is. Then nobody knows what became of the change: this very try
    /// may have been about to make it. What to do then is for [`Late`] to say.
    pub(crate) async fn in_time<T>(
        &self,
        asked: impl Future<Output = Result<T, Failure>>,
    ) -> Result<T, Failure> {
        timeout_at(self.end, asked)
            .await
            .unwrap_or_else(|_elapsed| Err(Failure::out_of_time(self.late)))
    }
}

#[cfg(test)]
#[path = "repeat_tests.rs"]
mod tests;
