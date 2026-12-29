//! Hears what is committed, and tells the keepers which pages to read again.

use std::sync::Arc;

use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use zettel_api::{PageId, WorkspaceId};
use zettel_db::{Committed, PageSet, WorkspaceSignal};

use super::shared::Shared;

/// Goes on until the server stops.
pub(super) async fn listen(shared: Arc<Shared>, mut commits: Receiver<Arc<Committed>>) {
    let stop = shared.stop.clone();
    while let Some(heard) = stop.run_until_cancelled(commits.recv()).await {
        match heard {
            Ok(commit) => hear(&shared, &commit),
            Err(RecvError::Lagged(count)) => {
                tracing::info!(
                    count,
                    "search has missed some commits, and compares its indexes"
                );
                compare_all(&shared);
            }
            // The database handle is gone, and with it the server.
            Err(RecvError::Closed) => return,
        }
    }
}

/// Every index that is open. Others are compared when somebody opens them.
fn compare_all(shared: &Shared) {
    shared.desks().values().for_each(|desk| desk.is_unsure());
}

fn hear(shared: &Arc<Shared>, commit: &Committed) {
    match commit {
        Committed::Account(_) => {}
        Committed::Resync => compare_all(shared),
        Committed::Workspace { id, signals } => {
            if signals.contains(&WorkspaceSignal::WorkspaceDeleted) {
                shared.desk(*id).is_deleted();
                return;
            }
            let pages: Vec<PageId> = signals.iter().flat_map(changed).copied().collect();
            if !pages.is_empty() {
                note(shared, *id, &pages);
            }
        }
    }
}

/// The pages of which an index has something else now.
fn changed(signal: &WorkspaceSignal) -> &[PageId] {
    match signal {
        WorkspaceSignal::BodyProjected(page) => std::slice::from_ref(page),
        WorkspaceSignal::Pages(
            PageSet::Appeared { page_ids, .. }
            | PageSet::Disappeared { page_ids, .. }
            | PageSet::Changed { page_ids, .. },
        ) => page_ids,
        // What concerns a page is in `Pages` as well.
        WorkspaceSignal::WorkspaceChanged
        | WorkspaceSignal::WorkspaceDeleted
        | WorkspaceSignal::MembersChanged
        | WorkspaceSignal::AccessChanged(_)
        | WorkspaceSignal::SpacesChanged(_)
        | WorkspaceSignal::FavoritesChanged(_)
        | WorkspaceSignal::InboxChanged(_)
        | WorkspaceSignal::TagsChanged(_)
        // A value that is searched for says so by itself, as a tag does.
        | WorkspaceSignal::Values { .. }
        | WorkspaceSignal::PropertiesChanged { .. }
        | WorkspaceSignal::TokenEnded(_) => &[],
    }
}

fn note(shared: &Arc<Shared>, workspace: WorkspaceId, pages: &[PageId]) {
    let desk = shared.desk(workspace);
    // If it was closed at this very moment, the next one compares everything when it opens.
    if desk.note(pages.iter().copied()).is_err() {
        shared.desk(workspace);
    }
    if !shared.db.knows_moves(workspace) {
        desk.is_unsure();
    }
}
