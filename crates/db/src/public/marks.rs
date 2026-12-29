//! Telling the readers of pages that a public link shows them now, or does not any more.
//!
//! Whether a page is public is part of what its readers get of it, and it changes without the page being touched: by a
//! link on it or above it, and by where it is. Whatever changes that says so with the signal for pages that are to be
//! read again ([`PageSet::Changed`] with the list that they keep), one for each access list. So it goes to whoever can
//! read the page, which is whoever is told that it is public, and names it to nobody else.
//!
//! A page may have several links. What they show together is the most that one of them shows ([`shown_by`]), and
//! only a change of that changes a mark: a second link that shows the same is told to nobody, and the end of one
//! of two is not either.

use std::collections::BTreeMap;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessListId, PageId, PublicLink, PublicReach, WorkspaceId};

use super::not_over;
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

/// What the links of one page show together: the most that one of them does, and `None` without a link.
pub(super) fn shown_by(links: &[PublicLink]) -> Option<PublicReach> {
    links.iter().map(|link| link.settings.shows).max()
}

/// The pages that show less now than before some of their links were taken away, each with what it showed
/// before: what [`marks_changed`] is to be asked about. `ended` has what each link that is gone showed.
///
/// A link that was over already showed nothing any more. It is told like the others, because nobody was told
/// when its date came.
pub(super) async fn shown_less(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    ended: &[(PageId, PublicReach)],
) -> Result<Vec<(PageId, PublicReach)>, DbError> {
    let mut before: BTreeMap<PageId, PublicReach> = BTreeMap::new();
    for (page, reach) in ended {
        let most = before.entry(*page).or_insert(*reach);
        *most = (*most).max(*reach);
    }
    if before.is_empty() {
        return Ok(Vec::new());
    }
    let pages: Vec<Uuid> = before.keys().map(|page| page.0).collect();
    // Not everybody who ends a link holds the lock of the workspace (`end_links_of`), so two can take the last
    // two links of a page away at the same moment, and neither sees the other's go. A link that somebody else is
    // taking away does not count here, and one that counts stays until this is committed: whoever takes it away
    // next sees what is true by then. Otherwise neither of the two would tell anybody.
    let left: Vec<(Uuid, bool)> = sqlx::query_as(concat!(
        "SELECT still.page_id, bool_or(still.shows = 'page_and_below') FROM (
           SELECT l.page_id, l.shows FROM public_links l
            WHERE l.workspace_id = $1 AND l.page_id = ANY($2) AND ",
        not_over!("l"),
        " FOR KEY SHARE SKIP LOCKED) still
          GROUP BY still.page_id"
    ))
    .bind(workspace.0)
    .bind(pages)
    .fetch_all(&mut *conn)
    .await?;
    let still: BTreeMap<PageId, PublicReach> = left
        .into_iter()
        .map(|(page, has_below)| (PageId(page), reach_with(has_below)))
        .collect();
    let less = before.into_iter().filter_map(|(page, gone)| {
        let now = still.get(&page).copied();
        let was = now.map_or(gone, |now| now.max(gone));
        (now != Some(was)).then_some((page, was))
    });
    Ok(less.collect())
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
    /// Announces that the links of a page show something else together than `before`, if they do, to the readers
    /// of every page that either of the two shows.
    pub(super) async fn tell_shown(
        &mut self,
        page: PageId,
        before: Option<PublicReach>,
        now: Option<PublicReach>,
    ) -> Result<(), DbError> {
        match before.max(now) {
            Some(most) if before != now => self.tell_marks(&[(page, most)]).await,
            Some(_) | None => Ok(()),
        }
    }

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
