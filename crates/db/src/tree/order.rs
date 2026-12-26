//! Where a page goes among its siblings.
//!
//! Hidden pages and those in the trash are siblings too. A new position is therefore never one that a
//! page has which the caller cannot see, and a page that comes back from the trash is where it was.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessListId, ApiErrorCode, PageId, PageOrder, Position};

use super::announce::announce;
use super::position::{between, sequence};
use super::{Container, LivePage};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::write::WorkspaceTx;
use crate::{DbError, PageSet, Refusal};

impl Refusal {
    /// For a page to go before or after that is somewhere else, that the caller cannot see, or that does
    /// not exist: they must not be told apart.
    pub(crate) const NOT_A_SIBLING: Self = Self::new(
        ApiErrorCode::BadRequest,
        "there is no such page to go before or after",
    );
}

/// Longer positions make every page of a list longer to send. They come from putting pages in the same
/// gap again and again.
const LONGEST: usize = 64;

/// A page in the place where another one goes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sibling {
    id: PageId,
    position: Position,
    is_readable: bool,
}

/// A gap in a list of siblings: the new one gets this `index`.
#[derive(Debug, PartialEq, Eq)]
struct Gap<'a> {
    index: usize,
    before: Option<&'a Position>,
    after: Option<&'a Position>,
}

/// The gap that `order` means. `None` if it names a page that is not there, as far as the caller can see.
fn neighbours(siblings: &[Sibling], order: PageOrder) -> Option<Gap<'_>> {
    let find = |page: PageId| {
        siblings
            .iter()
            .position(|sibling| sibling.id == page && sibling.is_readable)
    };
    let index = match order {
        PageOrder::First => 0,
        PageOrder::Last => siblings.len(),
        PageOrder::Before { page_id } => find(page_id)?,
        PageOrder::After { page_id } => find(page_id)? + 1,
    };
    let position = |index: usize| siblings.get(index).map(|sibling| &sibling.position);
    Some(Gap {
        index,
        before: index.checked_sub(1).and_then(position),
        after: position(index),
    })
}

/// The position for a page that goes in `place`: a new one, or `moving`, which may be there already.
/// Gives all the others new positions when there is little room left between two of them.
pub(super) async fn position_in(
    tx: &mut WorkspaceTx,
    place: &Container,
    order: PageOrder,
    moving: Option<&LivePage>,
) -> Result<Position, DbError> {
    place.belongs_to(tx)?;
    moving.map_or(Ok(()), |page| page.belongs_to(tx))?;
    let moving = moving.map(LivePage::page_id);
    let mut siblings = siblings(tx, place).await?;
    siblings.retain(|sibling| Some(sibling.id) != moving);
    let gap = neighbours(&siblings, order).ok_or(Refusal::NOT_A_SIBLING)?;
    let position = between(gap.before, gap.after)?;
    if position.as_str().len() <= LONGEST {
        return Ok(position);
    }
    let mut positions = sequence(siblings.len() + 1)?;
    let own = positions.remove(gap.index);
    let ids = siblings.iter().map(|sibling| sibling.id);
    let renumbered = ids
        .zip(positions)
        .chain(moving.map(|page| (page, own.clone())));
    renumber(tx, place, renumbered.collect()).await?;
    Ok(own)
}

#[derive(FromRow)]
struct SiblingRow {
    id: Uuid,
    position: String,
    is_readable: bool,
}

/// Every page in `place`, in order. In two halves, so that each can use an index.
async fn siblings(tx: &mut WorkspaceTx, place: &Container) -> Result<Vec<Sibling>, DbError> {
    let sql = concat!(
        readable_cte!(),
        ", there AS (
           SELECT p.id, p.position, p.access_list_id FROM pages p
            WHERE p.workspace_id = $1 AND p.parent_id = $6
           UNION ALL
           SELECT p.id, p.position, p.access_list_id FROM pages p
            WHERE $6::uuid IS NULL AND p.workspace_id = $1 AND p.space_id = $5 AND p.parent_id IS NULL
         )
         SELECT id, position, access_list_id IN (SELECT id FROM readable) AS is_readable
           FROM there ORDER BY position"
    );
    let rows = as_reader::<SiblingRow>(sql, tx.scope())
        .bind(place.space_id().0)
        .bind(place.parent_id().map(|parent| parent.0));
    let rows = rows.fetch_all(tx.conn()).await?;
    let siblings = rows.into_iter().map(|row| {
        Ok(Sibling {
            id: PageId(row.id),
            position: decode(row.position)?,
            is_readable: row.is_readable,
        })
    });
    siblings.collect()
}

/// Stores new positions for pages in `place`, all at once: the key that keeps siblings apart is checked
/// after the statement. Leaves out a page that is still somewhere else.
async fn renumber(
    tx: &mut WorkspaceTx,
    place: &Container,
    positions: Vec<(PageId, Position)>,
) -> Result<(), DbError> {
    let (ids, positions): (Vec<Uuid>, Vec<String>) = positions
        .into_iter()
        .map(|(page, position)| (page.0, String::from(position)))
        .unzip();
    let changed: Vec<(Uuid, Uuid, bool)> = sqlx::query_as(
        "UPDATE pages p SET position = new.position
           FROM unnest($2::uuid[], $3::text[]) AS new (id, position)
          WHERE p.workspace_id = $1 AND p.id = new.id AND p.space_id = $4
            AND p.parent_id IS NOT DISTINCT FROM $5 AND p.position <> new.position
         RETURNING p.id, p.access_list_id, p.trashed_at IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids)
    .bind(positions)
    .bind(place.space_id().0)
    .bind(place.parent_id().map(|parent| parent.0))
    .fetch_all(tx.conn())
    .await?;
    let live = changed
        .into_iter()
        .filter(|(_, _, is_live)| *is_live)
        .map(|(page, list, _)| (PageId(page), AccessListId(list)));
    announce(tx, live, |list, page_ids| PageSet::Changed {
        before: list,
        after: list,
        page_ids,
    });
    Ok(())
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
