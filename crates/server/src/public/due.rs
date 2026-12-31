//! Taking public links away at the moment at which their time is over, so that nobody goes on seeing "Public" on a
//! page that no link shows. What there is to do says `Db::end_links_that_are_due`.

use std::time::Duration;

use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use zettel_db::Db;

/// After the database could not be asked.
const TRY_AGAIN: Duration = Duration::from_secs(5);

/// Goes on until `stop` is cancelled. What is under way then is undone, and the next server does it at its start.
pub async fn run_public_links(db: Db, stop: CancellationToken) {
    let work = async {
        loop {
            match db.end_links_that_are_due().await {
                // Only to look sooner: whether it was told or not says nothing.
                Ok(pause) => drop(timeout(pause, db.links_due()).await),
                Err(error) => {
                    tracing::warn!(
                        ?error,
                        "cannot take away the public links whose time is over"
                    );
                    sleep(TRY_AGAIN).await;
                }
            }
        }
    };
    // `None`: it was stopped, the only way out.
    let _: Option<()> = stop.run_until_cancelled(work).await;
}
