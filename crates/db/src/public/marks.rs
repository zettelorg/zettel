//! Telling the readers of pages that a public link shows them now, or does not any more.
//!
//! Whether a page is public is part of what its readers get of it, and it changes without the page being touched: by a
//! link on it or above it, and by where it is. Whatever changes that says so with the signal for pages that are to be
//! read again ([`PageSet::Changed`] with the list that they keep), one for each access list. So it goes to whoever can
//! read the page, which is whoever is told that it is public, and names it to nobody else.
//!
//! A page may have several links, and each has a keeper of its own. **Whoever makes a link, changes what one shows
//! or ends one tells the readers of what that link shows or showed, always**, and never asks first what the other
//! links of the page show. Not everybody who ends a link holds the lock of the workspace (the end of an account does not),
//! so what one transaction reads of another link may be on its way out, or in, at that very moment: two that each
//! decide from such a reading can both be silent, and leave a page public that looks private. An announcement too
//! many only makes somebody read a page again. So there is no function here that says whether a mark has changed.
//! `tests/db/public/beside.rs` has the races.

use std::collections::BTreeMap;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, PublicReach, WorkspaceId};

use crate::write::WorkspaceTx;
use crate::{DbError, PageSet, WorkspaceSignal};

/// What a link shows, by whether the pages below its page are among it.
pub(super) fn reach_with(has_below: bool) -> PublicReach {
    if has_below {
        PublicReach::PageAndBelow
    } else {
        PublicReach::Page
    }
}

/// What to announce when a link on each of these pages comes, goes, or shows more or less than before: the page
/// itself, and with [`PublicReach::PageAndBelow`] the pages below it down to those that are restricted. Pages in the
/// trash are not among them: nobody is told that one of those is public.
///
/// This is `shows_page_cte!` the other way round, from the link down. `tests/db/public/told.rs` compares the two.
pub(crate) async fn marks_changed(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    links: &[(PageId, PublicReach)],
) -> Result<Vec<WorkspaceSignal>, DbError> {
    if links.is_empty() {
        return Ok(Vec::new());
    }
    let pages: Vec<Uuid> = links.iter().map(|(page, _)| page.0).collect();
    let below: Vec<bool> = links
        .iter()
        .map(|(_, reach)| *reach == PublicReach::PageAndBelow)
        .collect();
    let marked: Vec<(Uuid, Uuid)> = sqlx::query_as(
        "WITH RECURSIVE marked AS (
           SELECT p.id, p.access_list_id, l.has_below
             FROM unnest($2::uuid[], $3::boolean[]) AS l (page_id, has_below)
             JOIN pages p ON p.workspace_id = $1 AND p.id = l.page_id AND p.trashed_at IS NULL
           UNION
           SELECT p.id, p.access_list_id, TRUE FROM marked
             JOIN pages p ON p.workspace_id = $1 AND p.parent_id = marked.id AND p.trashed_at IS NULL
            WHERE marked.has_below
              AND NOT EXISTS (SELECT 1 FROM access_lists a
                               WHERE a.workspace_id = $1 AND a.page_id = p.id AND a.inherits_from IS NULL)
         ) SELECT DISTINCT id, access_list_id FROM marked",
    )
    .bind(workspace.0)
    .bind(pages)
    .bind(below)
    .fetch_all(conn)
    .await?;
    let mut by_list: BTreeMap<AccessListId, Vec<PageId>> = BTreeMap::new();
    for (page, list) in marked {
        by_list
            .entry(AccessListId(list))
            .or_default()
            .push(PageId(page));
    }
    let signals = by_list.into_iter().map(|(list, mut page_ids)| {
        page_ids.sort_unstable();
        WorkspaceSignal::Pages(PageSet::Changed {
            before: list,
            after: list,
            page_ids,
        })
    });
    Ok(signals.collect())
}

impl WorkspaceTx {
    /// Announces what [`marks_changed`] says of these links, if the transaction is committed.
    pub(crate) async fn tell_marks(
        &mut self,
        links: &[(PageId, PublicReach)],
    ) -> Result<(), DbError> {
        let workspace = self.scope().workspace_id();
        for signal in marks_changed(self.conn(), workspace, links).await? {
            self.signal(signal);
        }
        Ok(())
    }
}
