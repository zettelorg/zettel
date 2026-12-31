//! Goes through the pages that search has to read again because of something that very many of them have, such as the name
//! of a tag. What waits is in the database, so it can be left at any moment.

use std::time::Duration;

use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use zettel_db::{Db, in_time};

/// How often to look whether there is something to do. Mostly somebody says so.
const LOOK_AGAIN: Duration = Duration::from_secs(10);

/// How long to wait for a database that is gone.
const TRY_AGAIN: Duration = Duration::from_secs(1);

/// Runs until `stop` is cancelled. One server runs this once.
pub async fn read_pages_again(db: Db, stop: CancellationToken) {
    // `None`: it was stopped, the only way out. A step that runs is undone, and is the next server's first.
    let _: Option<()> = stop.run_until_cancelled(run(&db)).await;
}

async fn run(db: &Db) {
    loop {
        match in_time(db.read_again_step()).await {
            Ok(true) => {}
            // Only to look sooner: whether it was told or not says nothing.
            Ok(false) => {
                let _: Result<(), _> = timeout(LOOK_AGAIN, db.read_again_due()).await;
            }
            Err(error) => {
                tracing::warn!(?error, "cannot have pages read again for search");
                sleep(TRY_AGAIN).await;
            }
        }
    }
}
