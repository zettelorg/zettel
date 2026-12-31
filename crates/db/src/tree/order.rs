//! Where a page goes among its siblings, or among other things in an order of their own.
//!
//! Hidden pages and those in the trash are siblings too. A new position is therefore never one that a
//! page has which the caller cannot see, and a page that comes back from the trash is where it was.

use anyhow::anyhow;
use sqlx::FromRow;
use uuid::Uuid;
use zettel_api::{
    AccessListId, ApiErrorCode, ListPlace, OptionId, PageId, PageOrder, Position, PropertyId, Side,
    SpaceId, SpaceOrder, ViewId,
};

use super::announce::announce_changed;
use super::position::{PositionError, sequence, several_between};
use super::{Container, LivePage};
use crate::access::{as_reader, readable_cte};
use crate::codec::{decode, uuids};
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

impl Refusal {
    /// For a page to go before or after that is somewhere else, that the caller cannot see, or that does
    /// not exist: they must not be told apart.
    pub(crate) const NOT_A_SIBLING: Self = Self::new(
        ApiErrorCode::BadRequest,
        "there is no such page to go before or after, or it is not where the request says",
    );

    /// The same for the page that a request names on this side.
    pub(crate) const fn no_sibling(side: Side) -> Self {
        Self::NOT_A_SIBLING.in_field(side.field())
    }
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

impl<Id> From<ListPlace<Id>> for Order<Id> {
    fn from(place: ListPlace<Id>) -> Self {
        match place {
            ListPlace::First => Self::First,
            ListPlace::Last => Self::Last,
            ListPlace::After(id) => Self::After(id),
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

/// Where several things go in an ordered list, one behind the other.
struct Places<Id> {
    positions: Vec<Position>,
    /// As in [`Place`].
    renumbered: Vec<(Id, Position)>,
}

/// Between which two new positions go. `None` is the end of the list on that side.
#[derive(Debug)]
struct Gap {
    low: Option<Position>,
    high: Option<Position>,
}

/// Whether there are as many positions in a [`Gap`] as somebody wants there.
#[derive(Debug)]
enum Room {
    At(Vec<Position>),
    /// Not without some that are too long. Everything in the list needs a new one then.
    Full,
}

impl Gap {
    fn room(&self, count: usize) -> Result<Room, DbError> {
        match several_between(self.low.as_ref(), self.high.as_ref(), count) {
            Ok(positions) if positions.iter().all(|it| it.as_str().len() <= LONGEST) => {
                Ok(Room::At(positions))
            }
            Ok(_) | Err(PositionError::TooLong(_)) => Ok(Room::Full),
            Err(bug @ (PositionError::NotOrdered | PositionError::Malformed)) => Err(bug.into()),
        }
    }
}

/// Finds the place that `order` means among `others`, which are in order and do not include it.
/// `unknown` is for an order that names none of those the caller sees.
pub(crate) fn place<Id: Copy + PartialEq>(
    others: &[Other<Id>],
    order: impl Into<Order<Id>>,
    unknown: Refusal,
) -> Result<Place<Id>, DbError> {
    let Places {
        positions,
        renumbered,
    } = places(others, order.into(), 1, unknown)?;
    Ok(Place {
        position: the_only(positions)?,
        renumbered,
    })
}

/// What has a place in such a list: something with an id.
pub(crate) trait Listed: Copy + PartialEq {
    fn read(id: Uuid) -> Self;
    fn id(self) -> Uuid;
}

macro_rules! listed {
    ($($id:ident),+) => {
        $(impl Listed for $id {
            fn read(id: Uuid) -> Self {
                Self(id)
            }

            fn id(self) -> Uuid {
                self.0
            }
        })+
    };
}
listed!(OptionId, PropertyId, ViewId);

/// A list that has its places in a table of its own: the options of a property, the columns of a database or its views.
/// Nobody else changes it before the end of the transaction.
pub(crate) struct ListInOrder<Id> {
    others: Vec<Other<Id>>,
    /// Gives the things `$3` the positions `$4`, in the list of `$2`.
    renumber: &'static str,
    /// Whose list it is.
    of: Uuid,
}

impl<Id: Listed> ListInOrder<Id> {
    /// `read` gives the ids and the positions in the list of `$2`, in order.
    pub(crate) async fn read(
        tx: &mut WorkspaceTx,
        of: Uuid,
        (read, renumber): (&'static str, &'static str),
    ) -> Result<Self, DbError> {
        let rows: Vec<(Uuid, String)> = sqlx::query_as(read)
            .bind(tx.scope().workspace_id().0)
            .bind(of)
            .fetch_all(tx.conn())
            .await?;
        let others = rows.into_iter().map(|(id, position)| {
            Ok(Other {
                id: Id::read(id),
                position: decode(position)?,
                is_shown: true,
            })
        });
        Ok(Self {
            others: others.collect::<Result<_, DbError>>()?,
            renumber,
            of,
        })
    }

    pub(crate) fn len(&self) -> usize {
        self.others.len()
    }

    pub(crate) fn has(&self, id: Id) -> bool {
        self.others.iter().any(|other| other.id == id)
    }

    /// Takes one out, and says where it stood in the words of a request. `None` if it is not in the list.
    pub(crate) fn take(&mut self, id: Id) -> Option<ListPlace<Id>> {
        let at = self.others.iter().position(|other| other.id == id)?;
        self.others.remove(at);
        let before = at.checked_sub(1).and_then(|before| self.others.get(before));
        Some(ListPlace::behind(before.map(|other| other.id)))
    }

    /// The position for one that goes there. All others get new ones if there is no room.
    pub(crate) async fn find(
        &self,
        tx: &mut WorkspaceTx,
        to: ListPlace<Id>,
        unknown: Refusal,
    ) -> Result<Position, DbError> {
        let Place {
            position,
            renumbered,
        } = place(&self.others, to, unknown)?;
        if !renumbered.is_empty() {
            let (ids, positions): (Vec<Uuid>, Vec<String>) = renumbered
                .into_iter()
                .map(|(id, position)| (id.id(), String::from(position)))
                .unzip();
            sqlx::query(self.renumber)
                .bind(tx.scope().workspace_id().0)
                .bind(self.of)
                .bind(ids)
                .bind(positions)
                .execute(tx.conn())
                .await?;
        }
        Ok(position)
    }
}

/// The same for `count` things, which go to that place one behind the other.
fn places<Id: Copy + PartialEq>(
    others: &[Other<Id>],
    order: Order<Id>,
    count: usize,
    unknown: Refusal,
) -> Result<Places<Id>, DbError> {
    let find = |id: Id| {
        let found = others
            .iter()
            .position(|other| other.is_shown && other.id == id);
        found.ok_or(unknown)
    };
    // How many come before it.
    let index = match order {
        Order::First => 0,
        Order::Last => others.len(),
        Order::Before(other) => find(other)?,
        Order::After(other) => find(other)? + 1,
    };
    let position = |index: usize| others.get(index).map(|other| other.position.clone());
    let gap = Gap {
        low: index.checked_sub(1).and_then(position),
        high: position(index),
    };
    match gap.room(count)? {
        Room::At(positions) => Ok(Places {
            positions,
            renumbered: Vec::new(),
        }),
        Room::Full => {
            let mut rest = sequence(others.len() + count)?;
            let positions = rest.drain(index..index + count).collect();
            let others = others.iter().map(|other| other.id);
            Ok(Places {
                positions,
                renumbered: others.zip(rest).collect(),
            })
        }
    }
}

/// For an order that names a page which is not among those that the caller sees there.
fn not_there(order: Order<PageId>) -> Refusal {
    match order {
        // These name none.
        Order::First | Order::Last => Refusal::NOT_A_SIBLING,
        Order::Before(_) => Refusal::no_sibling(Side::Before),
        Order::After(_) => Refusal::no_sibling(Side::After),
    }
}

fn the_only(positions: Vec<Position>) -> Result<Position, DbError> {
    let found = positions.into_iter().next();
    found.ok_or_else(|| DbError::Internal(anyhow!("a page was to get a position and got none")))
}

/// The position for a new page that goes in `container`: see [`positions_in`].
pub(super) async fn position_in(
    tx: &mut WorkspaceTx,
    container: &Container,
    order: impl Into<Order<PageId>>,
) -> Result<Position, DbError> {
    the_only(find_positions(tx, container, order.into(), (&[], 1)).await?)
}

/// The positions for `moving`, which go in `container` one behind the other, in this order. They may be there already.
/// Reads only the pages that they go between, because a folder may have thousands. If there is no room left between
/// those, it reads all of them and gives all new positions.
pub(super) async fn positions_in(
    tx: &mut WorkspaceTx,
    container: &Container,
    order: impl Into<Order<PageId>>,
    moving: &[&LivePage],
) -> Result<Vec<Position>, DbError> {
    for page in moving {
        page.belongs_to(tx)?;
    }
    let ids: Vec<PageId> = moving.iter().map(|page| page.page_id()).collect();
    find_positions(tx, container, order.into(), (&ids, ids.len())).await
}

/// `count` positions one behind the other, where the pages `moving` do not count, wherever they are now.
async fn find_positions(
    tx: &mut WorkspaceTx,
    container: &Container,
    order: Order<PageId>,
    (moving, count): (&[PageId], usize),
) -> Result<Vec<Position>, DbError> {
    container.belongs_to(tx)?;
    let gap = gap(tx, container, order, moving).await?;
    if let Room::At(positions) = gap.room(count)? {
        return Ok(positions);
    }
    let mut siblings = siblings(tx, container).await?;
    siblings.retain(|sibling| !moving.contains(&sibling.id));
    let Places {
        positions,
        mut renumbered,
    } = places(&siblings, order, count, not_there(order))?;
    // Those that are there already have positions that others may get.
    renumbered.extend(moving.iter().copied().zip(positions.iter().cloned()));
    renumber(tx, container, renumbered).await?;
    Ok(positions)
}

/// The position of one page at most, whether or not the caller sees it: the first in this direction (`""` is up,
/// `"DESC"` is down) of those that `$which` keeps, below the page `$6` or, without one, at the top of the space `$5`.
/// `$7` are pages that do not count.
///
/// In two halves, of which one is always empty: so each can be read in the order of an index, which ends with the first
/// row, however many pages there are. Below a page that is `pages_sibling_position_key`, and at the top of a space
/// `pages_at_the_top`: that key has the pages at the top of all spaces mixed.
macro_rules! nearest {
    ($which:literal, $direction:literal) => {
        concat!(
            "(SELECT p.position FROM pages p
               WHERE p.workspace_id = $1 AND p.parent_id = $6 AND p.id <> ALL($7::uuid[]) ",
            $which,
            " ORDER BY p.position ",
            $direction,
            " LIMIT 1)
             UNION ALL
             (SELECT p.position FROM pages p
               WHERE $6::uuid IS NULL AND p.workspace_id = $1 AND p.space_id = $5 AND p.parent_id IS NULL
                 AND p.id <> ALL($7::uuid[]) ",
            $which,
            " ORDER BY p.position ",
            $direction,
            " LIMIT 1)"
        )
    };
}

/// The position of the page `$8`, if it is there and the caller sees it, and that of the next one on one side of
/// it, whether or not they see that.
macro_rules! beside {
    ($which:literal, $direction:literal) => {
        concat!(
            readable_cte!(),
            ", named AS MATERIALIZED (
               SELECT p.position FROM pages p
                WHERE p.workspace_id = $1 AND p.id = $8 AND p.space_id = $5 AND p.parent_id IS NOT DISTINCT FROM $6
                  AND p.id <> ALL($7::uuid[]) AND (p.access_list_id IN (SELECT id FROM readable)) IS TRUE
             )
             SELECT named.position, next.position FROM named LEFT JOIN LATERAL (",
            nearest!($which, $direction),
            ") next ON TRUE"
        )
    };
}

/// Between which pages of `container` those go that `order` puts there, without looking at the others. `moving` are
/// not among them, wherever they are now.
async fn gap(
    tx: &mut WorkspaceTx,
    container: &Container,
    order: Order<PageId>,
    moving: &[PageId],
) -> Result<Gap, DbError> {
    let place = (container, moving);
    match order {
        Order::First => Ok(Gap {
            low: None,
            high: at_the_end(tx, nearest!("", ""), place).await?,
        }),
        Order::Last => Ok(Gap {
            low: at_the_end(tx, nearest!("", "DESC"), place).await?,
            high: None,
        }),
        Order::Before(page_id) => {
            let sql = beside!("AND p.position < named.position", "DESC");
            let (named, next) = next_to(tx, sql, place, page_id)
                .await?
                .ok_or(not_there(order))?;
            Ok(Gap {
                low: next,
                high: Some(named),
            })
        }
        Order::After(page_id) => {
            let sql = beside!("AND p.position > named.position", "");
            let (named, next) = next_to(tx, sql, place, page_id)
                .await?
                .ok_or(not_there(order))?;
            Ok(Gap {
                low: Some(named),
                high: next,
            })
        }
    }
}

/// What `nearest!` finds. `None` if there is no other page.
async fn at_the_end(
    tx: &mut WorkspaceTx,
    sql: &'static str,
    (container, moving): (&Container, &[PageId]),
) -> Result<Option<Position>, DbError> {
    let found = as_reader::<(String,)>(sql, tx.scope())
        .bind(container.space_id().0)
        .bind(container.parent_id().map(|parent| parent.0))
        .bind(uuids(moving));
    let found = found.fetch_optional(tx.conn()).await?;
    found.map(|(position,)| decode(position)).transpose()
}

/// What `beside!` finds: the position of `named`, and that of the next one. `None` if `named` is not there.
async fn next_to(
    tx: &mut WorkspaceTx,
    sql: &'static str,
    (container, moving): (&Container, &[PageId]),
    named: PageId,
) -> Result<Option<(Position, Option<Position>)>, DbError> {
    let found = as_reader::<(String, Option<String>)>(sql, tx.scope())
        .bind(container.space_id().0)
        .bind(container.parent_id().map(|parent| parent.0))
        .bind(uuids(moving))
        .bind(named.0);
    let found = found.fetch_optional(tx.conn()).await?;
    let Some((named, next)) = found else {
        return Ok(None);
    };
    Ok(Some((decode(named)?, next.map(decode).transpose()?)))
}

#[derive(FromRow)]
struct SiblingRow {
    id: Uuid,
    position: String,
    is_shown: bool,
}

/// Every page in `container`, in order, for when all of them get new positions. In two halves, so that each can use
/// an index.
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

#[cfg(test)]
#[path = "neighbour_tests.rs"]
mod neighbour_tests;
