//! Waiting for what whoever searches has just changed themselves.
//!
//! Nobody waits for what others have changed. See `zettel_db::search::own`, which knows who has changed what.

use zettel_api::IndexState;
use zettel_db::Scope;
use zettel_db::search::StillUnread;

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

/// Waits for a moment until the index has what the caller has changed. That moment begins with each change and not with
/// the search, so one that is never read holds back one search and not every one.
///
/// Call it before the search takes its turn: others wait for that. It holds no connection while it waits.
pub(super) async fn wait(search: &Search, scope: &Scope) -> Result<OwnChanges, AppError> {
    let (db, patience) = (&search.shared.db, search.shared.patience.own);
    let unread = db.own_changes(scope).await?;
    if unread.is_empty() {
        return Ok(OwnChanges::Read);
    }
    let desk = search.desk(scope.workspace_id());
    // If that is closed meanwhile, the next one reads them before anybody searches in it.
    let _hurried = desk.hurry(unread.awaited(patience));
    Ok(tokio::select! {
        read = db.own_changes_read(scope, &unread, patience) => match read {
            Ok(()) => OwnChanges::Read,
            Err(StillUnread) => OwnChanges::Missing,
        },
        // Then whoever searches is told that, and there is nothing to wait for.
        () = desk.no_search() => OwnChanges::Missing,
    })
}

#[cfg(test)]
#[path = "own_tests.rs"]
mod tests;
