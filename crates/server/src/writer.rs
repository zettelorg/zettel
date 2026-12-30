//! Keeps the right to write the text of pages, which only one server on a database has.
//!
//! The lock is on a connection of its own. When that breaks, another server may have the lock by now, so no
//! save begins until it is held again. That is no reason to stop: Postgres is restarted now and then, and
//! people go on typing meanwhile. Whether somebody has written in between, the database knows.

use std::time::Duration;

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use zettel_api::StorageState;
use zettel_db::body::{ServerLock, TakenBack, Writer};
use zettel_db::{Db, DbError};
use zettel_server::Collab;

const CHECK_EVERY: Duration = Duration::from_secs(5);
const ASK_EVERY: Duration = Duration::from_secs(1);

/// Whether this server may go on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Right {
    Kept,
    /// Another server has written since.
    Lost,
}

/// Goes on until `stop`, or until another server has taken over, which ends all pages here. Gives the lock
/// back, to be let go of when nothing is written any more.
pub(crate) async fn keep(
    (db, mut lock): (Db, ServerLock),
    writer: Writer,
    collab: Collab,
    stop: CancellationToken,
) -> ServerLock {
    let watching = async {
        while watch(&db, &mut lock, &writer, &collab).await == Right::Kept {}
        tracing::error!("another server writes in this database now, so this one stops");
        collab.give_way();
    };
    // Whether it was stopped or has lost its right: there is nothing more to watch.
    let _ = stop.run_until_cancelled(watching).await;
    lock
}

/// Looks at the lock from time to time. If it is gone, nothing is saved until it is back. Nor is anything while nobody
/// knows of too many saves whether they are stored: people are told so then, and what they type waits.
async fn watch(db: &Db, lock: &mut ServerLock, writer: &Writer, collab: &Collab) -> Right {
    let mut storage = StorageState::Ok;
    loop {
        sleep(CHECK_EVERY).await;
        let Err(error) = lock.check().await else {
            let now = if db.holds_back_saves() {
                StorageState::Degraded
            } else {
                StorageState::Ok
            };
            if now != storage {
                match now {
                    StorageState::Degraded => tracing::warn!(
                        "nothing is saved for now: Postgres waits until its copies on other machines have what was saved \
                         before. Are those there that its setting synchronous_standby_names is about?"
                    ),
                    StorageState::Ok => tracing::info!("pages are saved again"),
                }
                storage = now;
                collab.set_storage(now);
            }
            continue;
        };
        report(
            error,
            "the lock of the server is in doubt, and nothing is saved until it is held again",
        );
        collab.set_storage(StorageState::Degraded);
        let right = win_back(lock, writer).await;
        if right == Right::Kept {
            tracing::info!("the lock of the server is held again, and pages are saved");
            collab.set_storage(StorageState::Ok);
        }
        return right;
    }
}

async fn win_back(lock: &mut ServerLock, writer: &Writer) -> Right {
    loop {
        match lock.take_back(writer).await {
            Ok(TakenBack::Yes) => return Right::Kept,
            Ok(TakenBack::Replaced) => return Right::Lost,
            // Maybe by the connection that this server had before.
            Ok(TakenBack::Held) => {
                tracing::warn!("the lock of the server is held by somebody else")
            }
            Err(error) => report(error, "the lock of the server cannot be taken back yet"),
        }
        sleep(ASK_EVERY).await;
    }
}

fn report(error: DbError, what: &str) {
    tracing::warn!(error = ?anyhow::Error::from(error), "{what}");
}
