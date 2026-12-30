//! Several pages at once: which of them go by themselves and which go along, and one answer about all of them.
//!
//! A page that is named and is below another one that is named too goes along with that, wherever it goes. Whoever marks
//! a page and what is in it means one thing, and nothing falls out of the page that it is in by that.

use std::collections::{BTreeMap, BTreeSet};

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, ApiErrorCode, MovedPages, PageId, PageNode, PageRestore, PagesMove, PagesRestore,
    PagesWere, SeveralPages,
};

use super::moves::{Relocated, relocate_all};
use super::read::read_nodes;
use super::{LivePage, PageInTrash};
use crate::codec::uuids;
use crate::one_of_several::all_or_none;
use crate::public::Publicities;
use crate::tenancy::note_old_place;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Named, Refusal, Scope};

impl Refusal {
    /// For a page that comes back below another one, but not into what it was in. [`Refusal::PARENT_TRASHED`] would send
    /// the caller to look for another place, which is not what is missing.
    pub(crate) const BETWEEN_TRASHED: Self = Self::new(
        ApiErrorCode::ParentTrashed,
        "this page goes back to where it was below another one of `page_ids`, but the page that it was in stays in the \
         trash: name that one too, or take this one out in a request of its own, with a place for it",
    );
}

/// Whether a page is somewhere below another one that is named with it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Within {
    NoOther,
    Another,
}

/// What becomes of the thing that a page is in, when all of the named pages leave the trash. It is always there if none
/// of them is in the trash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Above {
    /// It is a space or a live page, or comes back too.
    IsThere,
    /// It comes back, and the page with it: they went to the trash together.
    BringsIt,
    StaysInTheTrash,
}

/// How one page of a request stands to the others.
#[derive(Debug, Clone, Copy)]
struct Nested {
    within: Within,
    above: Above,
}

#[derive(FromRow)]
struct NestedRow {
    page: Uuid,
    is_below: bool,
    is_parent_trashed: bool,
    /// Whether the page above leaves the trash, by itself or with one further up.
    does_parent_leave: bool,
    /// Whether the page went to the trash together with the one above.
    is_with_parent: bool,
}

impl From<&NestedRow> for Nested {
    fn from(row: &NestedRow) -> Self {
        let above = match (row.is_parent_trashed, row.does_parent_leave) {
            (true, true) if row.is_with_parent => Above::BringsIt,
            (true, true) | (false, _) => Above::IsThere,
            (true, false) => Above::StaysInTheTrash,
        };
        let within = if row.is_below {
            Within::Another
        } else {
            Within::NoOther
        };
        Self { within, above }
    }
}

/// How the pages of a request, live or in the trash, stand to each other.
struct Nesting(BTreeMap<PageId, Nested>);

impl Nesting {
    /// Goes up from each of the pages. `with_first` holds as long as the pages on the way, from the one above on, went to
    /// the trash together: a page leaves it with what went there with it, and with nothing else.
    async fn of(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<Self, DbError> {
        let rows: Vec<NestedRow> = sqlx::query_as(
            "WITH RECURSIVE up AS (
               SELECT p.id AS page, p.trash_root_id AS own_root, p.parent_id, 0 AS steps,
                      FALSE AS is_named, NULL::uuid AS first_root, FALSE AS with_first
                 FROM pages p WHERE p.workspace_id = $1 AND p.id = ANY($2)
               UNION ALL
               SELECT up.page, up.own_root, p.parent_id, up.steps + 1, p.id = ANY($2),
                      CASE WHEN up.steps = 0 THEN p.trash_root_id ELSE up.first_root END,
                      CASE WHEN up.steps = 0 THEN p.trash_root_id IS NOT NULL
                           ELSE up.with_first AND p.trash_root_id IS NOT DISTINCT FROM up.first_root END
                 FROM up JOIN pages p ON p.workspace_id = $1 AND p.id = up.parent_id
             )
             SELECT page, bool_or(is_named) AS is_below,
                    bool_or(steps = 1 AND first_root IS NOT NULL) AS is_parent_trashed,
                    bool_or(is_named AND with_first) AS does_parent_leave,
                    coalesce(bool_or(steps = 1 AND first_root = own_root), FALSE) AS is_with_parent
               FROM up GROUP BY page",
        )
        .bind(tx.scope().workspace_id().0)
        .bind(uuids(pages))
        .fetch_all(tx.conn())
        .await?;
        let rows = rows.iter().map(|row| (PageId(row.page), Nested::from(row)));
        Ok(Self(rows.collect()))
    }

    /// Nobody can delete a page while the transaction has the lock.
    fn get(&self, page: PageId) -> Result<Nested, DbError> {
        let found = self.0.get(&page).copied();
        found.ok_or_else(|| Refusal::NO_PAGE.about_page(page))
    }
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
        let mut tops = Self {
            pages: Vec::with_capacity(pages.len()),
            went_along: Vec::new(),
        };
        if pages.len() == 1 {
            tops.pages = pages;
            return Ok(tops);
        }
        let ids: Vec<PageId> = pages.iter().map(LivePage::page_id).collect();
        let nesting = Nesting::of(tx, &ids).await?;
        for page in pages {
            match nesting.get(page.page_id())?.within {
                Within::NoOther => tops.pages.push(page),
                Within::Another => tops.went_along.push(page.page_id()),
            }
        }
        Ok(tops)
    }
}

/// These pages as the caller sees them now, in this order.
async fn as_they_are(tx: &mut WorkspaceTx, pages: &[PageId]) -> Result<Vec<PageNode>, DbError> {
    let scope = tx.scope().clone();
    let nodes = read_nodes(tx.conn(), &scope, uuids(pages)).await?;
    let mut nodes: BTreeMap<_, _> = nodes.into_iter().map(|node| (node.id, node)).collect();
    let found = pages.iter().map(|page| {
        let node = nodes.remove(page);
        node.ok_or_else(|| Refusal::NO_PAGE.about_page(*page))
    });
    found.collect()
}

/// What there is to say about `pages`, which were just put somewhere.
async fn told(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    went_along: Vec<PageId>,
    Relocated { readers, was }: Relocated,
) -> Result<MovedPages, DbError> {
    let pages = as_they_are(tx, pages).await?;
    let was = was.into_iter().map(PagesWere::from).collect();
    Ok(MovedPages::new(pages, went_along, readers, was))
}

/// What becomes of a page that is in the trash.
#[derive(Debug, Clone, Copy)]
enum Leaves {
    WithAnother,
    ToWhereItWas,
    ToAnotherPlace,
}

/// How a page leaves the trash. One that is below another one stays in that, wherever it goes.
fn leaves(page: Nested, to: &PageRestore) -> Result<Leaves, Refusal> {
    match (to, page.within, page.above) {
        (PageRestore::Into(_), Within::NoOther, _) => Ok(Leaves::ToAnotherPlace),
        (_, _, Above::BringsIt) => Ok(Leaves::WithAnother),
        (_, _, Above::IsThere) => Ok(Leaves::ToWhereItWas),
        (_, Within::Another, Above::StaysInTheTrash) => Err(Refusal::BETWEEN_TRASHED),
        (PageRestore::Original, Within::NoOther, Above::StaysInTheTrash) => {
            Err(Refusal::PARENT_TRASHED)
        }
    }
}

/// What became of pages that were in the trash.
pub(super) struct BroughtBack {
    /// Those that were put somewhere, in the order in which they were named.
    put: Vec<PageId>,
    /// Those that came back with another one of them.
    went_along: Vec<PageId>,
    pub(super) relocated: Relocated,
}

/// Takes pages out of the trash: back to where they were, or to another place by the rules of a move.
///
/// One that is below another one goes back to where it was in any case, and stays in that.
///
/// # Errors
///
/// As for [`Db::restore_page`], about the pages for which it is so, and [`Refusal::BETWEEN_TRASHED`].
pub(super) async fn bring_back(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
    to: &PageRestore,
) -> Result<BroughtBack, DbError> {
    let trashed = tx.pages_in_trash(pages, AccessLevel::Edit).await?;
    let nesting = Nesting::of(tx, pages).await?;
    let each = trashed.into_iter().map(|page| (page.page_id(), page));
    let trashed = all_or_none(each, Named::Pages, |page: PageInTrash| {
        let leaves = leaves(nesting.get(page.page_id())?, to)?;
        Ok((page, leaves))
    })?;
    let (mut put, mut went_along) = (Vec::new(), Vec::new());
    let (mut to_restore, mut elsewhere) = (Vec::new(), BTreeSet::new());
    for (page, leaves) in trashed {
        let id = page.page_id();
        match leaves {
            Leaves::WithAnother => {
                went_along.push(id);
                continue;
            }
            Leaves::ToWhereItWas => {}
            Leaves::ToAnotherPlace => {
                elsewhere.insert(id);
            }
        }
        put.push(id);
        to_restore.push(page);
    }
    let live = PageInTrash::restore_all(to_restore, tx).await?;
    let (going, staying): (Vec<_>, Vec<_>) =
        (live.into_iter()).partition(|page| elsewhere.contains(&page.page_id()));
    let relocated = match to {
        PageRestore::Into(to) => relocate_all(tx, going, to, &Publicities::none()).await?,
        PageRestore::Original => Relocated::default(),
    };
    // A link was made while it was in the trash, or ended there. Whoever may take it out may say this.
    let staying = staying.iter().map(LivePage::page_id);
    let staying: Vec<_> = staying.map(|page| (page, AccessLevel::Full)).collect();
    tx.agree_to_publish_all(&Publicities::none(), &staying)
        .await?;
    Ok(BroughtBack {
        put,
        went_along,
        relocated,
    })
}

impl WorkspaceTx {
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
    /// As for [`Db::move_page`], about all of the pages for which it is so.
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
        let shown = tx.publicities(&ids).await?;
        let relocated = relocate_all(&mut tx, pages, to.to(), &shown).await?;
        let moved = told(&mut tx, &ids, went_along, relocated).await?;
        tx.tell_the_only(named);
        tx.commit().await?;
        Ok(moved)
    }

    /// Takes several pages out of the trash, each with what went there together with it: back to where they were, or to one
    /// other place, where they stand in the order in which they are named. All of them, or none.
    ///
    /// # Errors
    ///
    /// As for [`Db::restore_page`], about all of the pages for which it is so. `parent_trashed` also for a page below another
    /// one of them, if a page between the two is in the trash and is not named.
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
        let BroughtBack {
            put,
            went_along,
            relocated,
        } = bring_back(&mut tx, named.as_slice(), to.to()).await?;
        let moved = told(&mut tx, &put, went_along, relocated).await?;
        tx.tell_the_only(named);
        tx.commit().await?;
        Ok(moved)
    }
}
