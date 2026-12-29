//! Work that a server which stopped has left undone, or a room that had to go in a hurry, and the log that nobody
//! needs any more, and versions of pages that are too many for their age, and what is left of comments that
//! are gone or never were there.

use std::sync::Arc;
use std::time::Duration;

use tokio::time::{MissedTickBehavior, interval};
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

/// Begins at once, and goes on until `stop`. Everything here can be given up at any point, and is found
/// again.
pub(super) async fn run(rooms: Arc<Rooms>, stop: CancellationToken) {
    let work = async {
        let mut times = interval(EVERY);
        times.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = times.tick() => {}
                // Not at once: there may be more of them, and each question takes the same.
                () = rooms.left_behind.notified() => tokio::time::sleep(SOON).await,
            }
            if let Err(error) = catch_up(&rooms).await {
                tracing::warn!(error = ?anyhow::Error::from(error), "pages are settled later");
            }
            if let Err(error) = clean_up(&rooms).await {
                tracing::warn!(error = ?anyhow::Error::from(error), "the log is cleaned up later");
            }
            if let Err(error) = thin(&rooms).await {
                tracing::warn!(error = ?anyhow::Error::from(error), "versions of pages are thinned out later");
            }
            if let Err(error) = marks::left_behind(&rooms).await {
                tracing::warn!(error = ?anyhow::Error::from(error), "marks of deleted comments go later");
            }
            if let Err(error) = rooms.store.tidy_placings().await {
                tracing::warn!(
                    ?error,
                    "comment threads that are not there are taken away later"
                );
            }
        }
    };
    // `None`: it was stopped, the only way out.
    let _: Option<()> = stop.run_until_cancelled(work).await;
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
        tokio::time::sleep(PAUSE).await;
    }
    Ok(())
}

async fn thin(rooms: &Rooms) -> Result<(), DbError> {
    while rooms.store.thin_versions().await? > 0 {
        tokio::time::sleep(PAUSE).await;
    }
    Ok(())
}
