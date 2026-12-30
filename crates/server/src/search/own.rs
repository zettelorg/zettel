//! Waiting for what whoever searches has just changed themselves.
//!
//! Nobody waits for what others have changed. See `zettel_db::search::own`, which knows who has changed what.

use zettel_api::IndexState;
use zettel_db::Scope;

use super::service::Search;
use crate::app_error::AppError;

/// Whether a search finds what whoever searches has just changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[must_use]
pub(super) enum OwnChanges {
    Read,
    /// The index does not have all of it yet.
    Missing,
}

impl OwnChanges {
    /// What they are told of an index that is like this for everybody who can read the same.
    pub(super) fn on(self, index: IndexState) -> IndexState {
        match self {
            Self::Read => index,
            Self::Missing => IndexState::Building,
        }
    }
}

/// Waits for a moment until the index has what the caller has changed. Call it before the search takes its turn:
/// others wait for that. It holds no connection while it waits.
pub(super) async fn wait(search: &Search, scope: &Scope) -> Result<OwnChanges, AppError> {
    let shared = &search.shared;
    let changed = shared.db.own_changes(scope).await?;
    if changed.is_empty() {
        return Ok(OwnChanges::Read);
    }
    // If that is closed meanwhile, the next one reads them before anybody searches in it.
    let hurried = search.desk(scope.workspace_id()).hurry(changed);
    let read = shared.db.own_changes_read(scope, hurried.pages());
    Ok(
        match tokio::time::timeout(shared.patience.own, read).await {
            Ok(()) => OwnChanges::Read,
            Err(_elapsed) => OwnChanges::Missing,
        },
    )
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
