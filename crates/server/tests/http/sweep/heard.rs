//! Whatever changes what search has to know of a page is announced with the page. An index hears of nothing else, and
//! would find out an hour later.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::sync::broadcast::Receiver;
use zettel_db::{Committed, PageSet, WorkspaceSignal};
use zettel_test_support::TestDb;

/// Every live page with the version that search compares.
pub(super) type Versions = BTreeMap<String, String>;

pub(super) async fn versions(db: &TestDb) -> Result<Versions> {
    let rows = "SELECT id || ' ' || search_version FROM pages WHERE trashed_at IS NULL";
    let rows = db.texts(rows, &[]).await?.into_iter().flatten();
    let pairs = rows.map(|row| {
        let (page, version) = row.split_once(' ')?;
        Some((page.to_owned(), version.to_owned()))
    });
    pairs.collect::<Option<_>>().context("no version")
}

/// The pages that a commit names; `None` if it says that anything may have changed.
fn named(commit: &Committed) -> Option<BTreeSet<String>> {
    let signals = match commit {
        Committed::Account(_) => return Some(BTreeSet::new()),
        Committed::Resync => return None,
        Committed::Workspace { signals, .. } => signals,
    };
    let mut pages = BTreeSet::new();
    for signal in signals {
        match signal {
            WorkspaceSignal::WorkspaceDeleted => return None,
            WorkspaceSignal::BodyProjected(page) => {
                pages.insert(page.0.to_string());
            }
            WorkspaceSignal::SearchedAnew(page_ids) => {
                pages.extend(page_ids.iter().map(|page| page.0.to_string()));
            }
            WorkspaceSignal::Pages(
                PageSet::Appeared { page_ids, .. }
                | PageSet::Disappeared { page_ids, .. }
                | PageSet::Changed { page_ids, .. },
            )
            | WorkspaceSignal::Values { page_ids, .. } => {
                pages.extend(page_ids.iter().map(|page| page.0.to_string()))
            }
            WorkspaceSignal::WorkspaceChanged
            | WorkspaceSignal::MembersChanged
            | WorkspaceSignal::AccessChanged(_)
            | WorkspaceSignal::SpacesChanged(_)
            | WorkspaceSignal::FavoritesChanged(_)
            | WorkspaceSignal::InboxChanged(_)
            | WorkspaceSignal::TagsChanged(_)
            | WorkspaceSignal::SearchedLater(_)
            | WorkspaceSignal::PropertiesChanged { .. }
            | WorkspaceSignal::TokenEnded(_) => {}
        }
    }
    Some(pages)
}

/// Fails if a page changed between `before` and `after` that nobody was told of.
pub(super) async fn check(
    before: &Versions,
    after: &Versions,
    told: &mut Receiver<Arc<Committed>>,
) -> Result<()> {
    let differs = |page: &&String| before.get(*page) != after.get(*page);
    let changed = before.keys().chain(after.keys()).filter(differs);
    let mut untold: BTreeSet<String> = changed.cloned().collect();
    while !untold.is_empty() {
        let heard = tokio::time::timeout(Duration::from_secs(5), told.recv()).await;
        let heard = heard.with_context(|| format!("search is not told of {untold:?}"))??;
        let Some(pages) = named(&heard) else {
            return Ok(());
        };
        untold.retain(|page| !pages.contains(page));
    }
    Ok(())
}
