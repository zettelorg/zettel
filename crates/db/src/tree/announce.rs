//! Telling the readers of pages about a change.

use std::collections::BTreeMap;

use zettel_api::{AccessListId, PageId};

use crate::write::WorkspaceTx;
use crate::{PageSet, WorkspaceSignal};

/// Announces `pages`, each with its access list: one signal for each list, which goes to those who can
/// read that list and so names no page to anybody else.
pub(super) fn announce(
    tx: &mut WorkspaceTx,
    pages: impl IntoIterator<Item = (PageId, AccessListId)>,
    what: fn(AccessListId, Vec<PageId>) -> PageSet,
) {
    let mut by_list: BTreeMap<AccessListId, Vec<PageId>> = BTreeMap::new();
    for (page, list) in pages {
        by_list.entry(list).or_default().push(page);
    }
    for (list, page_ids) in by_list {
        tx.signal(WorkspaceSignal::Pages(what(list, page_ids)));
    }
}
