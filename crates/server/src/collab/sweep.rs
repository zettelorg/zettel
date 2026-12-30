//! Work that a server which stopped has left undone, or a room that had to go in a hurry, and the log that nobody
//! needs any more, and versions of pages that are too many for their age, and what is left of comments that
//! are gone or never were there.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::{Instant, sleep, sleep_until};
use tokio_util::sync::CancellationToken;
use zettel_db::DbError;
use zettel_db::body::{Behind, Needs};

use super::Rooms;
use super::marks;
use super::settle::{self, Work};

const EVERY: Duration = Duration::from_hours(1);
/// Each question looks at every page there is.
const AT_ONCE: u32 = 500;
/// How long pages wait that went in a hurry.
const SOON: Duration = Duration::from_secs(10);
/// Between two parts of the log, or of the versions, that are looked at.
const PAUSE: Duration = Duration::from_secs(1);

/// When to come back for what has failed: most likely the database was away for a moment.
const AGAIN: Duration = Duration::from_mins(1);

/// How a round went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Round {
    Whole,
    /// Some of it could not be done, and is still there.
    InPart,
}

impl Round {
    /// Looks at how one kind of work went. The others go on whatever came of it.
    fn note(&mut self, done: Result<(), impl Into<anyhow::Error>>, later: &'static str) {
        if let Err(error) = done {
            let error: anyhow::Error = error.into();
            tracing::warn!(?error, "{later}");
            *self = Self::InPart;
        }
    }
}

/// How long to wait after each round: an hour, or a minute if something has failed, and each time in a row twice as long
/// up to an hour.
#[derive(Debug)]
struct Pauses {
    after_failure: Duration,
}

impl Default for Pauses {
    fn default() -> Self {
        Self {
            after_failure: AGAIN,
        }
    }
}

impl Pauses {
    fn after(&mut self, round: Round) -> Duration {
        match round {
            Round::Whole => {
                *self = Self::default();
                EVERY
            }
            Round::InPart => {
                let pause = self.after_failure;
                self.after_failure = EVERY.min(pause * 2);
                pause
            }
        }
    }
}

/// Begins at once, and goes on until `stop`. Everything here can be given up at any point, and is found
/// again.
pub(super) async fn run(rooms: Arc<Rooms>, stop: CancellationToken) {
    let work = async {
        let mut pauses = Pauses::default();
        let mut next = Instant::now();
        loop {
            tokio::select! {
                () = sleep_until(next) => {}
                // Not at once: there may be more of them, and each question takes the same.
                () = rooms.left_behind.notified() => sleep(SOON).await,
            }
            let round = look(&rooms).await;
            next = Instant::now() + pauses.after(round);
        }
    };
    // `None`: it was stopped, the only way out.
    let _: Option<()> = stop.run_until_cancelled(work).await;
}

async fn look(rooms: &Arc<Rooms>) -> Round {
    let mut round = Round::Whole;
    round.note(catch_up(rooms).await, "pages are settled later");
    round.note(clean_up(rooms).await, "the log is cleaned up later");
    let what = "versions of pages are thinned out later";
    round.note(thin(rooms).await, what);
    let what = "marks of deleted comments go later";
    round.note(marks::left_behind(rooms).await, what);
    let placings = rooms.store.tidy_placings().await;
    let what = "comment threads that are not there are taken away later";
    round.note(placings.map(drop), what);
    round
}

/// Settles every page that is behind. One after the other: the jobs of open rooms go beside them.
async fn catch_up(rooms: &Arc<Rooms>) -> Result<(), DbError> {
    let mut after = None;
    loop {
        let behind = rooms.store.bodies_behind(after, AT_ONCE).await?;
        let Some(last) = behind.last() else {
            return Ok(());
        };
        after = Some(last.body.page_id());
        for page in behind {
            settle_one(rooms, page).await;
        }
    }
}

async fn settle_one(rooms: &Arc<Rooms>, page: Behind) {
    // An open room does it by itself.
    if rooms.registry.has(page.body) {
        return;
    }
    match page.needs {
        Needs::Settling => {
            // What went wrong is in the log, and the next time it is tried again.
            settle::settle(rooms, page.body, Work::of_closed_page()).await;
        }
        // It puts the text back, settles, and closes after a while.
        Needs::Room => {
            if let Ok(seat) = rooms.seat(page.body, None) {
                // Not too many at once.
                let _ = seat.opened().await;
            }
        }
    }
}

async fn clean_up(rooms: &Rooms) -> Result<(), DbError> {
    while rooms.store.clean_log().await? > 0 {
        sleep(PAUSE).await;
    }
    Ok(())
}

async fn thin(rooms: &Rooms) -> Result<(), DbError> {
    while rooms.store.thin_versions().await? > 0 {
        sleep(PAUSE).await;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_failed_is_tried_after_a_minute_and_then_ever_later() {
        let mut pauses = Pauses::default();
        let mut minutes = |round| pauses.after(round).as_secs() / 60;
        assert_eq!(minutes(Round::Whole), 60);
        let failed: Vec<_> = (0..8).map(|_| minutes(Round::InPart)).collect();
        assert_eq!(failed, [1, 2, 4, 8, 16, 32, 60, 60]);
        assert_eq!(minutes(Round::Whole), 60);
        assert_eq!(minutes(Round::InPart), 1);
    }
}
