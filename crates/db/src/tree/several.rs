//! Several pages at once: which of them go by themselves and which go along, and one answer about all of them.
//!
//! A page that is named and is below another one that is named too goes along with that, wherever it goes. Whoever marks
//! a page and what is in it means one thing, and nothing falls out of the page that it is in by that.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, MovedPages, NewPlace, PageId, PageRestore, PagesMove, PagesRestore, ParentRef,
    PlacedPage, ReadersOfPages, SeveralPages, Side, SpaceId,
};

use super::LivePage;
use super::moves::relocate_all;
use super::read::read_nodes;
use crate::access::{as_reader, readable_cte};
use crate::public::Publicity;
use crate::tenancy::note_old_place;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Refusal, Scope};

/// Whether a page is somewhere below another one that is named with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Within {
    NoOther,
    Another,
}

/// The pages of a request, live or in the trash, from the top of the tree down.
struct Nesting(Vec<(PageId, Within)>);

impl Nesting {
    async fn of(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<Self, DbError> {
        let rows: Vec<(Uuid, bool)> = sqlx::query_as(
            "WITH RECURSIVE up AS (
               SELECT p.id AS page, p.parent_id, 0 AS steps FROM pages p
                WHERE p.workspace_id = $1 AND p.id = ANY($2)
               UNION ALL
               SELECT up.page, p.parent_id, up.steps + 1 FROM up
                 JOIN pages p ON p.workspace_id = $1 AND p.id = up.parent_id
             )
             SELECT page, coalesce(bool_or(parent_id = ANY($2)), FALSE) FROM up
              GROUP BY page ORDER BY max(steps), page",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(uuids(pages))
        .fetch_all(tx.conn())
        .await?;
        let within = |is_below| match is_below {
            true => Within::Another,
            false => Within::NoOther,
        };
        let pages = rows.into_iter();
        Ok(Self(
            pages
                .map(|(page, is_below)| (PageId(page), within(is_below)))
                .collect(),
        ))
    }
}

fn uuids(pages: &[PageId]) -> Vec<Uuid> {
    pages.iter().map(|page| page.0).collect()
}

/// Pages that go somewhere together, of which none is below another one, in the order in which they were named.
#[derive(Debug)]
pub(crate) struct Tops {
    pub(super) pages: Vec<LivePage>,
    /// Those that were named and are below one of `pages`. They go along with it, and come back with it.
    went_along: Vec<PageId>,
}

impl Tops {
    pub(crate) async fn of(tx: &mut WorkspaceTx, pages: Vec<LivePage>) -> Result<Self, DbError> {
        let ids: Vec<PageId> = pages.iter().map(LivePage::page_id).collect();
        let Nesting(nesting) = Nesting::of(tx, &ids).await?;
        let below = nesting.into_iter().filter(|(_, it)| *it == Within::Another);
        let below: BTreeSet<PageId> = below.map(|(page, _)| page).collect();
        let is_top = |page: &LivePage| !below.contains(&page.page_id());
        Ok(Self {
            pages: pages.into_iter().filter(is_top).collect(),
            went_along: ids.into_iter().filter(|it| below.contains(it)).collect(),
        })
    }
}

/// What the pages `$5` are in, as far as the caller can see it, and the page that each of them stands after, of those
/// that they can see there. In two halves, of which one is always empty: so each can be read in the order of an index.
const PLACES: &str = concat!(
    readable_cte!(),
    "SELECT p.id, p.parent_id, p.space_id,
            coalesce(CASE WHEN p.parent_id IS NULL THEN top.id ELSE above.access_list_id END
                       IN (SELECT id FROM readable), FALSE) AS is_seen,
            beside.id AS beside
       FROM pages p
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN access_lists top
         ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
       LEFT JOIN LATERAL (
         (SELECT s.id FROM pages s
           WHERE s.workspace_id = $1 AND s.parent_id = p.parent_id
             AND s.position < p.position AND s.trashed_at IS NULL
             AND (s.access_list_id IN (SELECT id FROM readable)) IS TRUE
           ORDER BY s.position DESC LIMIT 1)
         UNION ALL
         (SELECT s.id FROM pages s
           WHERE p.parent_id IS NULL AND s.workspace_id = $1 AND s.space_id = p.space_id
             AND s.parent_id IS NULL AND s.position < p.position AND s.trashed_at IS NULL
             AND (s.access_list_id IN (SELECT id FROM readable)) IS TRUE
           ORDER BY s.position DESC LIMIT 1)
       ) beside ON TRUE
      WHERE p.workspace_id = $1 AND p.id = ANY($5)"
);

#[derive(FromRow)]
struct PlaceRow {
    id: Uuid,
    parent_id: Option<Uuid>,
    space_id: Uuid,
    /// Whether the caller sees what the page is in.
    is_seen: bool,
    beside: Option<Uuid>,
}

impl PlaceRow {
    /// Where the page is, said as a place to go to. `None` if the caller cannot see what it is in.
    fn place(&self) -> Option<NewPlace> {
        let parent = match self.parent_id {
            Some(page) => ParentRef::Page {
                page_id: PageId(page),
            },
            None => ParentRef::Space {
                space_id: SpaceId(self.space_id),
            },
        };
        let place = match self.beside {
            None => NewPlace::first_in(parent),
            Some(beside) => NewPlace::NextTo {
                page_id: PageId(beside),
                side: Side::After,
                within: Some(parent),
            },
        };
        self.is_seen.then_some(place)
    }
}

/// Where pages are now, for whoever wants them back there later. One is missing if the caller cannot see what it is in.
type Places = BTreeMap<PageId, NewPlace>;

async fn places(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<Places, DbError> {
    let rows = as_reader::<PlaceRow>(PLACES, tx.scope()).bind(uuids(pages));
    let rows = rows.fetch_all(tx.conn()).await?;
    let places = rows
        .iter()
        .filter_map(|row| Some((PageId(row.id), row.place()?)));
    Ok(places.collect())
}

/// These pages as the caller sees them now, each with where it was.
async fn placed(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    mut was: Places,
) -> Result<Vec<PlacedPage>, DbError> {
    let scope = tx.scope().clone();
    let nodes = read_nodes(tx.conn(), &scope, uuids(pages)).await?;
    let mut nodes: BTreeMap<_, _> = nodes.into_iter().map(|node| (node.id, node)).collect();
    let placed = pages.iter().map(|page| {
        let now = nodes.remove(page);
        let now = now.ok_or_else(|| DbError::from(Refusal::NO_PAGE).about_page(*page))?;
        Ok(PlacedPage::new(now, was.remove(page)))
    });
    placed.collect()
}

/// What became of pages that were in the trash.
pub(super) struct BroughtBack {
    /// Those that were put somewhere, in the order in which they were named.
    put: Vec<PageId>,
    /// Those that came back with another one of them.
    went_along: Vec<PageId>,
    pub(super) readers: Vec<ReadersOfPages>,
}

/// Pages that are live again, each where it was, before any of them goes elsewhere.
#[derive(Default)]
struct OutOfTheTrash {
    went_along: BTreeSet<PageId>,
    /// Those that stay where they are now.
    where_they_were: Vec<PageId>,
    elsewhere: BTreeMap<PageId, LivePage>,
}

/// The first step of [`bring_back`].
async fn take_out(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    to: &PageRestore,
) -> Result<OutOfTheTrash, DbError> {
    let mut trashed = BTreeMap::new();
    for page in pages.iter().copied() {
        let found = tx.page_in_trash(page, AccessLevel::Edit).await;
        let found = found.map_err(|error| error.about_page(page))?;
        trashed.insert(page, found);
    }
    let Nesting(nesting) = Nesting::of(tx, pages).await?;
    let mut back = BTreeSet::new();
    let mut out = OutOfTheTrash::default();
    for (page, within) in nesting {
        let Some(found) = trashed.remove(&page) else {
            continue;
        };
        if back.contains(&page) {
            out.went_along.insert(page);
            continue;
        }
        let goes_elsewhere = match (to, within) {
            (PageRestore::Into(_), Within::NoOther) => true,
            (PageRestore::Into(_), Within::Another) | (PageRestore::Original, _) => false,
        };
        if !goes_elsewhere && !found.can_go_back(tx).await? {
            return Err(DbError::from(Refusal::PARENT_TRASHED).about_page(page));
        }
        let restored = found.restore(tx).await?;
        back.extend(restored.all);
        if goes_elsewhere {
            out.elsewhere.insert(page, restored.page);
        } else {
            out.where_they_were.push(page);
        }
    }
    Ok(out)
}

/// Takes pages out of the trash: back to where they were, or to another place by the rules of a move.
///
/// From the top of the tree down, so that a page can go back into another one that comes back with it. One that is below
/// another one goes back to where it was in any case, and stays in that.
///
/// # Errors
///
/// As for [`Db::restore_page`], about the first page where it is so.
pub(super) async fn bring_back(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    to: &PageRestore,
) -> Result<BroughtBack, DbError> {
    let OutOfTheTrash {
        went_along,
        where_they_were,
        mut elsewhere,
    } = take_out(tx, pages, to).await?;
    let readers = match to {
        PageRestore::Original => Vec::new(),
        PageRestore::Into(to) => {
            let going = pages.iter().filter_map(|page| elsewhere.remove(page));
            let going = going.map(|page| (page, Publicity::NotPublic)).collect();
            relocate_all(tx, going, to).await?
        }
    };
    for page in where_they_were {
        // A link was made while it was in the trash, or ended there. Whoever may take it out may say this.
        let agreed = tx.agree_to_publish(page, Publicity::NotPublic, AccessLevel::Full);
        agreed.await.map_err(|error| error.about_page(page))?;
    }
    let all = pages.iter().copied();
    let (went_along, put) = all.partition(|page| went_along.contains(page));
    Ok(BroughtBack {
        put,
        went_along,
        readers,
    })
}

impl WorkspaceTx {
    /// Several pages to change, in the order in which they are named.
    ///
    /// # Errors
    ///
    /// As for [`WorkspaceTx::live_page`], about the first page where it is so.
    pub(crate) async fn live_pages(
        &mut self,
        pages: &[PageId],
        need: AccessLevel,
    ) -> Result<Vec<LivePage>, DbError> {
        let mut live = Vec::with_capacity(pages.len());
        for page in pages.iter().copied() {
            let found = self.live_page(page, need).await;
            live.push(found.map_err(|error| error.about_page(page))?);
        }
        Ok(live)
    }

    /// Says what a change of several pages is about, if that is only one. The address does not name it, and the line about
    /// the change has room for one.
    pub(crate) fn tell_the_only(&mut self, pages: &SeveralPages) {
        if let Some(page) = pages.only() {
            self.tell_subject(page.0);
        }
    }
}

impl Db {
    /// Moves several pages with everything below them to one place, where they stand in the order in which they are named:
    /// all of them, or none.
    ///
    /// # Errors
    ///
    /// As for [`Db::move_page`], about the first page where it is so.
    pub async fn move_pages(&self, scope: &Scope, to: &PagesMove) -> Result<MovedPages, DbError> {
        retry(|| self.move_pages_once(scope, to)).await
    }

    async fn move_pages_once(&self, scope: &Scope, to: &PagesMove) -> Result<MovedPages, DbError> {
        let mut tx = self.write_in(scope).await?;
        let named = to.pages();
        let live = tx.live_pages(named.as_slice(), AccessLevel::Edit).await?;
        let Tops { pages, went_along } = Tops::of(&mut tx, live).await?;
        if let ([page], Some(_)) = (pages.as_slice(), named.only()) {
            note_old_place(&mut tx, page.space_id(), page.parent_id()).await?;
        }
        let ids: Vec<PageId> = pages.iter().map(LivePage::page_id).collect();
        let was = places(&mut tx, &ids).await?;
        let mut going = Vec::with_capacity(pages.len());
        for page in pages {
            let shown = tx.publicity(page.page_id()).await?;
            going.push((page, shown));
        }
        let readers = relocate_all(&mut tx, going, to.to()).await?;
        let pages = placed(&mut tx, &ids, was).await?;
        tx.tell_the_only(named);
        tx.commit().await?;
        Ok(MovedPages {
            pages,
            went_along,
            readers,
        })
    }

    /// Takes several pages out of the trash, each with what went there together with it: back to where they were, or to one
    /// other place, where they stand in the order in which they are named. All of them, or none.
    ///
    /// # Errors
    ///
    /// As for [`Db::restore_page`], about the first page where it is so.
    pub async fn restore_pages(
        &self,
        scope: &Scope,
        to: &PagesRestore,
    ) -> Result<MovedPages, DbError> {
        retry(|| self.restore_pages_once(scope, to)).await
    }

    async fn restore_pages_once(
        &self,
        scope: &Scope,
        to: &PagesRestore,
    ) -> Result<MovedPages, DbError> {
        let mut tx = self.write_in(scope).await?;
        let named = to.pages();
        let was = places(&mut tx, named.as_slice()).await?;
        let back = bring_back(&mut tx, named.as_slice(), to.to()).await?;
        let pages = placed(&mut tx, &back.put, was).await?;
        tx.tell_the_only(named);
        tx.commit().await?;
        Ok(MovedPages {
            pages,
            went_along: back.went_along,
            readers: back.readers,
        })
    }
}
