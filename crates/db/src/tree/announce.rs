//! Telling the readers of pages about a change.

use std::collections::BTreeMap;

use uuid::Uuid;
use zettel_api::{AccessListId, PageId};

use super::relabel::Relisted;
use crate::write::WorkspaceTx;
use crate::{PageSet, WorkspaceSignal};

/// Announces `pages`, each with its access list: one signal for each list, which goes to those who can
/// read that list and so names no page to anybody else.
fn announce(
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

/// The two ids that a statement returns for each page it changed: the page, and its list.
pub(super) fn with_lists(rows: Vec<(Uuid, Uuid)>) -> impl Iterator<Item = (PageId, AccessListId)> {
    rows.into_iter()
        .map(|(page, list)| (PageId(page), AccessListId(list)))
}

/// For pages that are new, or back from the trash.
pub(super) fn announce_new(
    tx: &mut WorkspaceTx,
    pages: impl IntoIterator<Item = (PageId, AccessListId)>,
) {
    announce(tx, pages, |after, page_ids| PageSet::Appeared {
        after,
        page_ids,
    });
}

/// For pages that go to the trash, or for good.
pub(super) fn announce_gone(
    tx: &mut WorkspaceTx,
    pages: impl IntoIterator<Item = (PageId, AccessListId)>,
) {
    announce(tx, pages, |before, page_ids| PageSet::Disappeared {
        before,
        page_ids,
    });
}

/// For pages to read again that keep their list.
pub(crate) fn announce_changed(
    tx: &mut WorkspaceTx,
    pages: impl IntoIterator<Item = (PageId, AccessListId)>,
) {
    let same = pages.into_iter().map(|(id, list)| Relisted {
        id,
        before: list,
        after: list,
    });
    announce_relisted(tx, same);
}

/// For pages to read again, whether or not they have another list now.
pub(super) fn announce_relisted(tx: &mut WorkspaceTx, pages: impl IntoIterator<Item = Relisted>) {
    let mut by_lists: BTreeMap<_, Vec<PageId>> = BTreeMap::new();
    for Relisted { id, before, after } in pages {
        by_lists.entry((before, after)).or_default().push(id);
    }
    for ((before, after), page_ids) in by_lists {
        tx.signal(WorkspaceSignal::Pages(PageSet::Changed {
            before,
            after,
            page_ids,
        }));
    }
}
