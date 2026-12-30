//! Where pages were, for whoever has just moved them: so they can put them back, or say where they came from.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{OldPlace, PageId, PagesWere, ParentRef, SpaceId};

use crate::DbError;
use crate::access::{as_reader, readable_cte};
use crate::codec::uuids;
use crate::write::WorkspaceTx;

/// The live page of `$siblings` that stands directly before `p`, of those that the reader can see: `s` is one of them.
/// It looks no further back than to the one of the pages `$5` that is before `p` there: what stood before that one is
/// found for it already.
macro_rules! before_it {
    ($siblings:literal) => {
        concat!(
            "(SELECT s.id FROM pages s WHERE s.workspace_id = $1 AND ",
            $siblings,
            " AND s.position < p.position AND s.position > p.behind AND s.trashed_at IS NULL
                 AND (s.access_list_id IN (SELECT id FROM readable)) IS TRUE
               ORDER BY s.position DESC LIMIT 1)"
        )
    };
}

/// What each of the pages `$5` is in, whether the reader can see that and could put it back there, and the page before
/// it that is none of `$5`, up to the next one of those (`before_it!`). What a page is in is in the trash if the page
/// has just come out of there by itself, to go somewhere else: nothing can be put there. Pages in the same thing come
/// together, in their order. In two halves, below a page and at the top of a space, so that each can be read in the
/// order of an index: see `nearest!` in `order.rs`.
const PLACES: &str = concat!(
    readable_cte!(),
    ", asked AS MATERIALIZED (
       SELECT p.id, p.space_id, p.parent_id, p.position,
              lag(p.position, 1, '') OVER (PARTITION BY p.space_id, p.parent_id ORDER BY p.position) AS behind
         FROM pages p WHERE p.workspace_id = $1 AND p.id = ANY($5)
     )
     SELECT p.id, p.space_id, p.parent_id,
            coalesce(CASE WHEN p.parent_id IS NULL THEN top.id ELSE above.access_list_id END
                       IN (SELECT id FROM readable), FALSE) AND above.trashed_at IS NULL AS is_shown,
            coalesce(",
    before_it!("s.parent_id = p.parent_id"),
    ", ",
    before_it!("p.parent_id IS NULL AND s.parent_id IS NULL AND s.space_id = p.space_id"),
    ") AS after
       FROM asked p
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN access_lists top
         ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
      ORDER BY p.space_id, p.parent_id, p.position"
);

#[derive(FromRow)]
struct PlaceRow {
    id: Uuid,
    space_id: Uuid,
    parent_id: Option<Uuid>,
    is_shown: bool,
    after: Option<Uuid>,
}

impl PlaceRow {
    fn parent(&self) -> ParentRef {
        match self.parent_id {
            Some(parent) => ParentRef::Page {
                page_id: PageId(parent),
            },
            None => ParentRef::Space {
                space_id: SpaceId(self.space_id),
            },
        }
    }
}

/// Pages with no other one between them that the caller can see, but for those that are asked about too: the place of the
/// first, and all of them in their order. So whoever puts them there together has each in its place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct StoodTogether {
    pub(super) place: OldPlace,
    pub(super) pages: Vec<PageId>,
}

impl From<StoodTogether> for PagesWere {
    fn from(StoodTogether { place, pages }: StoodTogether) -> Self {
        Self::new(pages, place)
    }
}

/// Where `pages` are now. Ask before they go somewhere else. A page is missing if the caller cannot see what it is in: then
/// they are not told what stands beside it either. It is missing as well if that is in the trash.
pub(super) async fn places_of(
    tx: &mut WorkspaceTx,
    pages: &[PageId],
) -> Result<Vec<StoodTogether>, DbError> {
    let rows = as_reader::<PlaceRow>(PLACES, tx.scope()).bind(uuids(pages));
    let rows = rows.fetch_all(tx.conn()).await?;
    let mut together: Vec<StoodTogether> = Vec::new();
    for row in rows.iter().filter(|row| row.is_shown) {
        let (page, parent) = (PageId(row.id), row.parent());
        let last = together.last_mut().filter(|it| it.place.parent == parent);
        match (row.after, last) {
            // There is nothing between it and the one before.
            (None, Some(last)) => last.pages.push(page),
            (after, _) => together.push(StoodTogether {
                place: OldPlace {
                    parent,
                    after: after.map(PageId),
                },
                pages: vec![page],
            }),
        }
    }
    Ok(together)
}
