//! Where a page goes among its siblings, or among other things in an order of their own.
//!
//! Hidden pages and those in the trash are siblings too. A new position is therefore never one that a
//! page has which the caller cannot see, and a page that comes back from the trash is where it was.

use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{AccessListId, ApiErrorCode, PageId, PageOrder, Position, SpaceId, SpaceOrder};

use super::announce::announce_changed;
use super::position::{PositionError, between, sequence};
use super::{Container, LivePage};
use crate::access::{as_reader, readable_cte};
use crate::codec::decode;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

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

/// Where somebody wants a thing in an ordered list, whatever it is a list of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order<Id> {
    First,
    Last,
    Before(Id),
    After(Id),
}

impl From<PageOrder> for Order<PageId> {
    fn from(order: PageOrder) -> Self {
        match order {
            PageOrder::First => Self::First,
            PageOrder::Last => Self::Last,
            PageOrder::Before { page_id } => Self::Before(page_id),
            PageOrder::After { page_id } => Self::After(page_id),
        }
    }
}

impl From<SpaceOrder> for Order<SpaceId> {
    fn from(order: SpaceOrder) -> Self {
        match order {
            SpaceOrder::First => Self::First,
            SpaceOrder::Last => Self::Last,
            SpaceOrder::Before { space_id } => Self::Before(space_id),
            SpaceOrder::After { space_id } => Self::After(space_id),
        }
    }
}

/// One of the things in an ordered list where another one goes: the siblings of a page, somebody's
/// favourites, or team spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Other<Id = PageId> {
    pub(crate) id: Id,
    pub(crate) position: Position,
    /// Whether the caller sees it there. It keeps its place in any case, but if they do not, they cannot
    /// name it, nor find out that it exists.
    pub(crate) is_shown: bool,
}

/// Where something goes in an ordered list.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct Place<Id = PageId> {
    pub(crate) position: Position,
    /// New positions for all the others, in the order they had, if there was no room left. Else empty.
    pub(crate) renumbered: Vec<(Id, Position)>,
}

/// Finds the place that `order` means among `others`, which are in order and do not include it.
/// `unknown` is for an order that names none of those the caller sees.
pub(crate) fn place<Id: Copy + PartialEq>(
    others: &[Other<Id>],
    order: impl Into<Order<Id>>,
    unknown: Refusal,
) -> Result<Place<Id>, DbError> {
    let find = |id: Id| {
        let found = others
            .iter()
            .position(|other| other.is_shown && other.id == id);
        found.ok_or(unknown)
    };
    // How many come before it.
    let index = match order.into() {
        Order::First => 0,
        Order::Last => others.len(),
        Order::Before(other) => find(other)?,
        Order::After(other) => find(other)? + 1,
    };
    let position = |index: usize| others.get(index).map(|other| &other.position);
    match between(index.checked_sub(1).and_then(position), position(index)) {
        Ok(position) if position.as_str().len() <= LONGEST => Ok(Place {
            position,
            renumbered: Vec::new(),
        }),
        Ok(_) | Err(PositionError::TooLong(_)) => {
            let mut positions = sequence(others.len() + 1)?;
            let position = positions.remove(index);
            let others = others.iter().map(|other| other.id);
            Ok(Place {
                position,
                renumbered: others.zip(positions).collect(),
            })
        }
        Err(bug @ (PositionError::NotOrdered | PositionError::Malformed)) => Err(bug.into()),
    }
}

/// The position for a page that goes in `container`: a new one, or `moving`, which may be there already.
/// Gives all the others new positions if there is no room left between two of them.
pub(super) async fn position_in(
    tx: &mut WorkspaceTx,
    container: &Container,
    order: impl Into<Order<PageId>>,
    moving: Option<&LivePage>,
) -> Result<Position, DbError> {
    container.belongs_to(tx)?;
    moving.map_or(Ok(()), |page| page.belongs_to(tx))?;
    let moving = moving.map(LivePage::page_id);
    let mut siblings = siblings(tx, container).await?;
    siblings.retain(|sibling| Some(sibling.id) != moving);
    let Place {
        position,
        mut renumbered,
    } = place(&siblings, order, Refusal::NOT_A_SIBLING)?;
    if !renumbered.is_empty() {
        // If it is there already, it has a position that one of the others may get.
        renumbered.extend(moving.map(|page| (page, position.clone())));
        renumber(tx, container, renumbered).await?;
    }
    Ok(position)
}

#[derive(FromRow)]
struct SiblingRow {
    id: Uuid,
    position: String,
    is_shown: bool,
}

/// Every page in `container`, in order. In two halves, so that each can use an index.
async fn siblings(tx: &mut WorkspaceTx, container: &Container) -> Result<Vec<Other>, DbError> {
    let sql = concat!(
        readable_cte!(),
        ", there AS (
           SELECT p.id, p.position, p.access_list_id FROM pages p
            WHERE p.workspace_id = $1 AND p.parent_id = $6
           UNION ALL
           SELECT p.id, p.position, p.access_list_id FROM pages p
            WHERE $6::uuid IS NULL AND p.workspace_id = $1 AND p.space_id = $5 AND p.parent_id IS NULL
         )
         SELECT id, position, access_list_id IN (SELECT id FROM readable) AS is_shown
           FROM there ORDER BY position"
    );
    let rows = as_reader::<SiblingRow>(sql, tx.scope())
        .bind(container.space_id().0)
        .bind(container.parent_id().map(|parent| parent.0));
    let rows = rows.fetch_all(tx.conn()).await?;
    let siblings = rows.into_iter().map(|row| {
        Ok(Other {
            id: PageId(row.id),
            position: decode(row.position)?,
            is_shown: row.is_shown,
        })
    });
    siblings.collect()
}

/// Stores new positions for pages in `container`, all at once: the key that keeps siblings apart is checked
/// after the statement. Leaves out a page that is still somewhere else.
async fn renumber(
    tx: &mut WorkspaceTx,
    container: &Container,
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
    .bind(container.space_id().0)
    .bind(container.parent_id().map(|parent| parent.0))
    .fetch_all(tx.conn())
    .await?;
    let live = changed
        .into_iter()
        .filter(|(_, _, is_live)| *is_live)
        .map(|(page, list, _)| (PageId(page), AccessListId(list)));
    announce_changed(tx, live);
    Ok(())
}

#[cfg(test)]
#[path = "order_tests.rs"]
mod tests;
