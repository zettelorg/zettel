//! Looking at the rules for whoever has other groups on the provider's list, a moment after it has said so. Who that is
//! is written down in the database with what the provider said, so a server that stops in between goes on with it.

use std::time::Duration;

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use zettel_db::{Db, DbError, in_time};

use crate::AppState;
use crate::sso::SsoProviderState;

/// How many are read at once. They are looked at one after another: many of them may be in the same workspace.
const AT_ONCE: u32 = 20;

/// When to look without being told: somebody may be due because an admin has let them in again.
const LOOK_AGAIN: Duration = Duration::from_secs(30);

/// How long to leave the database alone after a failure.
const TRY_AGAIN: Duration = Duration::from_secs(5);

/// Has the server look at once.
pub(crate) fn soon(state: &AppState) {
    if let Some(provider) = state.sso() {
        provider.list_changed.notify_one();
    }
}

/// Until `stop` is cancelled. One server runs this once. Without a provider it ends at once.
pub async fn follow_the_list(state: AppState, stop: CancellationToken) {
    let Some(provider) = state.sso().cloned() else {
        return;
    };
    let db = state.db().clone();
    while !stop.is_cancelled() {
        let pause = match some(&db, &provider, &stop).await {
            Ok(true) => continue,
            Ok(false) => LOOK_AGAIN,
            Err(error) => {
                tracing::warn!(%error, "the rules were not looked at for people on the provider's list");
                TRY_AGAIN
            }
        };
        tokio::select! {
            () = stop.cancelled() => {}
            () = provider.list_changed.notified(), if pause == LOOK_AGAIN => {}
            () = sleep(pause) => {}
        }
    }
}

/// `false` if there was nobody.
async fn some(
    db: &Db,
    provider: &SsoProviderState,
    stop: &CancellationToken,
) -> Result<bool, DbError> {
    let config = provider.config();
    let due = in_time(db.due_to_follow(&config.issuer, AT_ONCE)).await?;
    if due.is_empty() {
        db.empty_given_up().await?;
        return Ok(false);
    }
    let settings = config.group_rules();
    let rules = in_time(db.sso_rules_with(settings)).await?;
    let mut failed = Ok(true);
    for person in &due {
        if stop.is_cancelled() {
            break;
        }
        let groups = Some(person.groups());
        let followed = db.follow_all_rules(person.user, (settings, &rules), groups);
        match followed.await {
            Ok(_unknown) => {
                let done = in_time(db.was_followed(&config.issuer, person));
                done.await?;
            }
            Err(error) => {
                // They go to the end, so that nobody else waits for them for ever.
                let later = in_time(db.is_due_later(&config.issuer, person));
                later.await?;
                failed = Err(error);
            }
        }
    }
    failed
}
