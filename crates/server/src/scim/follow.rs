//! Looking at the rules for whoever has other groups on the provider's list, a moment after it has said so. Who that is
//! is written down in the database with what the provider said, so a server that stops in between goes on with it.

use std::time::Duration;

use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use zettel_db::DbError;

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
    while !stop.is_cancelled() {
        let pause = match some(&state, &provider, &stop).await {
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
    state: &AppState,
    provider: &SsoProviderState,
    stop: &CancellationToken,
) -> Result<bool, DbError> {
    let (db, config) = (state.db(), provider.config());
    let due = db.due_to_follow(&config.issuer, AT_ONCE).await?;
    if due.is_empty() {
        db.empty_given_up().await?;
        db.settle_scim_round(&config.issuer).await?;
        return Ok(false);
    }
    let settings = config.group_rules();
    let rules = db.sso_rules_with(settings).await?;
    let mut failed = Ok(true);
    for person in &due {
        if stop.is_cancelled() {
            break;
        }
        let groups = Some(person.groups());
        match db
            .follow_all_rules(person.user, (settings, &rules), groups)
            .await
        {
            Ok(_unknown) => db.was_followed(&config.issuer, person).await?,
            Err(error) => {
                // They go to the end, so that nobody else waits for them for ever.
                db.is_due_later(&config.issuer, person).await?;
                failed = Err(error);
            }
        }
    }
    failed
}
