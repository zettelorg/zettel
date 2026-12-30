//! The order of team spaces. A person sees only some of them, but positions are given out among all, so
//! that two never meet on the same one.

use uuid::Uuid;
use zettel_api::{AccessListId, ApiErrorCode, Position, SpaceId, SpaceOrder};

use super::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tree::position::between;
use crate::tree::{LockedSpace, Other, Place, place};
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal, WorkspaceSignal};

/// The order in which people see spaces, for an `ORDER BY` and to compare the rows of `spaces` by: team spaces in
/// their order, and then the private ones.
macro_rules! in_order_of_spaces {
    ($space:literal) => {
        concat!(
            $space,
            ".kind = 'private', ",
            $space,
            ".position, ",
            $space,
            ".id"
        )
    };
}
pub(crate) use in_order_of_spaces;

/// For a space that does not exist and for one that the caller cannot open: they must not be told apart.
const NO_NEIGHBOUR: Refusal = Refusal::new(
    ApiErrorCode::BadRequest,
    "`before_space_id` or `after_space_id` does not name another team space that you can open",
);

/// The same about what the request names it with.
const fn no_neighbour(order: SpaceOrder) -> Refusal {
    match order {
        // These name none.
        SpaceOrder::First | SpaceOrder::Last => NO_NEIGHBOUR.in_field("position"),
        SpaceOrder::Before { .. } => NO_NEIGHBOUR.in_field("before_space_id"),
        SpaceOrder::After { .. } => NO_NEIGHBOUR.in_field("after_space_id"),
    }
}

/// Every team space of the workspace in its order, hidden ones included. Nothing of them goes in an
/// answer.
async fn team_spaces(tx: &mut WorkspaceTx) -> Result<Vec<Other<SpaceId>>, DbError> {
    let sql = concat!(
        readable_cte!(),
        "SELECT s.id, s.position, dl.id IN (SELECT id FROM readable)
           FROM spaces s
           JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
          WHERE s.workspace_id = $1 AND s.kind = 'team' ORDER BY s.position"
    );
    let rows: Vec<(Uuid, String, bool)> = as_reader(sql, tx.scope()).fetch_all(tx.conn()).await?;
    let spaces = rows.into_iter().map(|(id, position, is_shown)| {
        Ok(Other {
            id: SpaceId(id),
            position: decode(position)?,
            is_shown,
        })
    });
    spaces.collect()
}

/// The position of a new team space, behind all others.
pub(super) async fn last_position(tx: &mut WorkspaceTx) -> Result<Position, DbError> {
    let spaces = team_spaces(tx).await?;
    Ok(between(spaces.last().map(|space| &space.position), None)?)
}

/// Moves a team space among the others, and announces every space whose position changes.
pub(super) async fn reorder(
    tx: &mut WorkspaceTx,
    space: &LockedSpace,
    order: SpaceOrder,
) -> Result<(), DbError> {
    space.belongs_to(tx)?;
    let mut others = team_spaces(tx).await?;
    let last = others.last().map(|space| space.position.clone());
    others.retain(|other| other.id != space.space_id());
    let Place {
        position,
        renumbered,
    } = place(&others, order, no_neighbour(order))?;
    let mut changed = renumbered;
    changed.push((space.space_id(), position));
    if changed.len() > 1 {
        behind(last, &mut changed)?;
    }
    store(tx, changed).await
}

/// Gives all of them positions behind `last`, in the order they have. The index on the positions of spaces
/// is checked row by row, so no new position may be one that another space still has.
fn behind(mut last: Option<Position>, spaces: &mut [(SpaceId, Position)]) -> Result<(), DbError> {
    spaces.sort_by(|(_, one), (_, other)| one.cmp(other));
    for (_, position) in spaces {
        *position = between(last.as_ref(), None)?;
        last = Some(position.clone());
    }
    Ok(())
}

async fn store(tx: &mut WorkspaceTx, changed: Vec<(SpaceId, Position)>) -> Result<(), DbError> {
    let (ids, positions): (Vec<Uuid>, Vec<String>) = changed
        .into_iter()
        .map(|(space, position)| (space.0, String::from(position)))
        .unzip();
    let lists: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE spaces s SET position = placed.position
           FROM unnest($2::uuid[], $3::text[]) AS placed (id, position)
           JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = placed.id AND dl.page_id IS NULL
          WHERE s.workspace_id = $1 AND s.id = placed.id
         RETURNING dl.id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids)
    .bind(positions)
    .fetch_all(tx.conn())
    .await?;
    for list in lists {
        tx.signal(WorkspaceSignal::SpacesChanged(AccessListId(list)));
    }
    Ok(())
}
