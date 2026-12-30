//! How long somebody waits for a file that the server fetches.
//!
//! A program gives up after a while, an AI client above all, and whoever waits keeps a connection and a place among the
//! requests of their account. So the first of an account waits for some seconds ([`Longest`]), and whoever finds them waiting for
//! [`A_MOMENT`], which is enough for most pictures. A request that brings several files with a text waits once, for all of them
//! together.

use std::time::Duration;

use tokio::time::Instant;
use zettel_api::UserId;

use super::coming::{Fetch, Fetched, Told};
use crate::content::MEMORY_PATIENCE;
use crate::http::{PLACE_PATIENCE, Share, Shares, TIME_LIMIT};

/// How long somebody waits, if nobody else of their account does. The programs of an account have three places, so two are
/// left for whatever else they ask.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Longest {
    /// For a file, and nothing after it but the line that shows it.
    ForAFile,
    /// For the files of a text, which is written after that.
    ForAText,
}

impl Longest {
    pub(super) const fn time(self) -> Duration {
        match self {
            Self::ForAFile => Duration::from_secs(20),
            Self::ForAText => Duration::from_secs(14),
        }
    }
}

// So that the answer is the one from here, also for whoever has waited for a place among the requests of their account, and
// for memory to write the text with.
const _: () = {
    let before = PLACE_PATIENCE.as_secs();
    assert!(before + Longest::ForAFile.time().as_secs() < TIME_LIMIT.as_secs());
    let after = MEMORY_PATIENCE.as_secs();
    assert!(before + Longest::ForAText.time().as_secs() + after < TIME_LIMIT.as_secs());
};

/// How long everybody else does. An AI client asks for ten pictures at once: through the two other places the last of them
/// gets in after two seconds, and whoever waits for a place does so for five.
pub(super) const A_MOMENT: Duration = Duration::from_millis(500);

/// How many in all wait for as long as [`Longest`] says. Each has a connection meanwhile: see the sum in `mod.rs`.
pub(super) const PATIENT: usize = 32;

/// Whom somebody counts for who waits as long as anybody may.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Patient {
    Of(UserId),
    OfAnybody,
}

/// Those who wait. Clones share it.
#[derive(Debug, Clone, Default)]
pub(super) struct Patience(Shares<Patient>);

/// Somebody who waits, until this moment.
#[derive(Debug)]
pub(super) struct Waits {
    until: Instant,
    _counted: Option<Share<Patient>>,
}

impl Patience {
    /// Counts `user` among those who wait, from now on until this is dropped.
    pub(super) fn begin(&self, user: UserId, longest: Longest) -> Waits {
        let counted = vec![(Patient::Of(user), 1), (Patient::OfAnybody, PATIENT)];
        let counted = self.0.take(counted);
        let time = if counted.is_some() {
            longest.time()
        } else {
            A_MOMENT
        };
        Waits {
            until: Instant::now() + time,
            _counted: counted,
        }
    }
}

impl Waits {
    /// What becomes of `fetch`. `None`: it is still coming when this one has waited long enough.
    pub(super) async fn told<N: Copy, F: Fetched>(&self, fetch: &Fetch<N, F>) -> Option<Told<F>> {
        fetch.told_until(self.until).await
    }
}
