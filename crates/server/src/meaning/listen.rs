//! Hears what is committed: which pages are to be read again, and which must be forgotten.

use std::sync::Arc;

use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::RecvError;
use zettel_api::WorkspaceId;
use zettel_db::{Committed, PageSet, WorkspaceSignal};

use super::{Shared, now};

/// Goes on until the database handle is gone, and with it the server.
pub(super) async fn listen(shared: &Shared, mut commits: Receiver<Arc<Committed>>) {
    loop {
        match commits.recv().await {
            Ok(commit) => hear(shared, &commit),
            Err(RecvError::Lagged(count)) => {
                tracing::info!(count, "search by meaning has missed some commits");
                begin_anew(shared);
            }
            Err(RecvError::Closed) => return,
        }
        shared.more.notify_one();
    }
}

pub(super) fn begin_anew(shared: &Shared) {
    shared.forget_all();
    shared.queue().find_all();
}

fn hear(shared: &Shared, commit: &Committed) {
    match commit {
        Committed::Account(_) => {}
        Committed::Resync => begin_anew(shared),
        Committed::Workspace { id, signals } => {
            if signals.contains(&WorkspaceSignal::WorkspaceDeleted) {
                shared.texts.forget(*id);
                shared.comments.forget(*id);
                shared.queue().forget(*id);
                // A model that has answered nowhere else any more need not stay.
                shared.queue().find_all();
                return;
            }
            signals.iter().for_each(|it| hear_one(shared, *id, it));
        }
    }
}

fn hear_one(shared: &Shared, workspace: WorkspaceId, signal: &WorkspaceSignal) {
    if let WorkspaceSignal::Pages(PageSet::Disappeared { page_ids, .. }) = signal {
        shared.texts.remove(workspace, page_ids);
        shared.comments.remove(workspace, page_ids);
        shared.queue().gone(workspace, page_ids);
        return;
    }
    // Somebody can have lost it. Whoever searches is told by their view of the index: this is only so that nothing of a page
    // stays in memory longer than it has to.
    if let WorkspaceSignal::Pages(PageSet::Changed {
        before,
        after,
        page_ids,
    }) = signal
        && before != after
    {
        shared.texts.remove(workspace, page_ids);
        shared.comments.remove(workspace, page_ids);
    }
    let pages = signal.in_search();
    if !pages.is_empty() {
        shared.texts.ask_again(workspace, pages);
        shared.comments.ask_again(workspace, pages);
        shared.queue().edited(workspace, pages, now());
    }
}
