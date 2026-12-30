//! Where a page was, for whoever has just moved it: so they can put it back, or say where it came from.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{OldPlace, PageId, ParentRef, SpaceId};

use super::LivePage;
use crate::access::{as_reader, readable_cte};
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

/// The live page of `$siblings` that stands directly before `p`, of those that the reader can see: `s` is one of them.
macro_rules! before_it {
    ($siblings:literal) => {
        concat!(
            "(SELECT s.id FROM pages s WHERE s.workspace_id = $1 AND ",
            $siblings,
            " AND s.position < p.position AND s.trashed_at IS NULL
                 AND (s.access_list_id IN (SELECT id FROM readable)) IS TRUE
               ORDER BY s.position DESC LIMIT 1)"
        )
    };
}

/// What the page `$5` is in, whether the reader can see that and put a page there, and the page before it. A page that
/// comes out of the trash to another place can be in one that is still there, and nothing goes into that. In two halves, below a page and at
/// the top of a space, so that each can be read in the order of an index: see `nearest!` in `order.rs`.
const PLACE: &str = concat!(
    readable_cte!(),
    "SELECT p.space_id, p.parent_id,
            coalesce(CASE WHEN p.parent_id IS NULL THEN top.id ELSE above.access_list_id END
                       IN (SELECT id FROM readable), FALSE) AND above.trashed_at IS NULL AS can_go_back,
            coalesce(",
    before_it!("s.parent_id = p.parent_id"),
    ", ",
    before_it!("p.parent_id IS NULL AND s.parent_id IS NULL AND s.space_id = p.space_id"),
    ") AS after
       FROM pages p
       LEFT JOIN pages above ON above.workspace_id = $1 AND above.id = p.parent_id
       LEFT JOIN access_lists top
         ON top.workspace_id = $1 AND top.space_id = p.space_id AND top.page_id IS NULL
      WHERE p.workspace_id = $1 AND p.id = $5"
);

#[derive(FromRow)]
struct PlaceRow {
    space_id: Uuid,
    parent_id: Option<Uuid>,
    can_go_back: bool,
    after: Option<Uuid>,
}

/// Where `page` is now. Ask before it goes somewhere else. `None` if the caller cannot see what it is in, or that is in the
/// trash: then they are not told what stands beside it either.
pub(super) async fn place_of(
    tx: &mut WorkspaceTx,
    page: &LivePage,
) -> Result<Option<OldPlace>, DbError> {
    page.belongs_to(tx)?;
    let row = as_reader::<PlaceRow>(PLACE, tx.scope()).bind(page.page_id().0);
    let row = row.fetch_optional(tx.conn()).await?;
    let PlaceRow {
        space_id,
        parent_id,
        can_go_back,
        after,
    } = row.ok_or(Refusal::NO_PAGE)?;
    let parent = match parent_id {
        Some(parent) => ParentRef::Page {
            page_id: PageId(parent),
        },
        None => ParentRef::Space {
            space_id: SpaceId(space_id),
        },
    };
    let place = OldPlace {
        parent,
        after: after.map(PageId),
    };
    Ok(can_go_back.then_some(place))
}
