//! How long somebody waits for files that the server fetches.
//!
//! A program gives up after a while, an AI client above all, and whoever waits keeps a connection and a place among the
//! requests of their account. So the first of an account waits for as long as its request has time, and whoever finds them
//! waiting for [`A_MOMENT`], which is enough for most pictures. A request that brings several files with a text waits once, for
//! all of them together.

use std::time::Duration;

use tokio::time::Instant;
use zettel_api::UserId;

use super::coming::{Fetch, Fetched, Told};
use crate::content::MEMORY_PATIENCE;
use crate::http::{Share, Shares, TIME_LIMIT};

/// The time that is left once a file has come, for the answer.
pub(super) const AFTER_A_FILE: Duration = Duration::from_secs(5);

/// The same for the files of a text: it is read and written after that, and may have to wait for memory.
pub(super) const AFTER_THE_FILES: Duration = Duration::from_secs(14);

const _: () = {
    assert!(AFTER_THE_FILES.as_secs() > MEMORY_PATIENCE.as_secs());
    assert!(TIME_LIMIT.as_secs() > 2 * AFTER_THE_FILES.as_secs());
};

/// How long everybody else waits. An AI client asks for ten pictures at once: through the two other places that the programs of
/// an account have, the last of them gets in after two seconds, and whoever waits for a place does so for five.
pub(super) const A_MOMENT: Duration = Duration::from_millis(500);

/// How many in all wait for longer. Each has a connection meanwhile: see the sum in `mod.rs`.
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
    /// Counts `user` among those who wait, from now on until this is dropped. `until` is for whoever may wait for long.
    pub(super) fn begin(&self, user: UserId, until: Instant) -> Waits {
        let counted = vec![(Patient::Of(user), 1), (Patient::OfAnybody, PATIENT)];
        let counted = self.0.take(counted);
        let until = match counted {
            Some(_) => until,
            None => until.min(Instant::now() + A_MOMENT),
        };
        Waits {
            until,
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
