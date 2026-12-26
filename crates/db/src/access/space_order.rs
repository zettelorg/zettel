//! The order of team spaces. A person sees only some of them, but positions are given out among all, so
//! that two never meet on the same one.

use uuid::Uuid;
use zettel_api::{AccessListId, ApiErrorCode, Position, SpaceId, SpaceOrder};

use super::{as_reader, readable_cte};
use crate::codec::decode;
use crate::tree::LockedSpace;
use crate::tree::position::between;
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal, WorkspaceSignal};

/// For a space that does not exist and for one that the caller cannot open: they must not be told apart.
const NO_NEIGHBOUR: Refusal = Refusal::new(
    ApiErrorCode::BadRequest,
    "`order` does not name another team space that you can open",
);

/// Positions get longer as spaces are put between others again and again. When one would be longer than
/// this, all of them get new ones.
const LONGEST: usize = 64;

/// A team space among the others.
struct Placed {
    id: SpaceId,
    list: AccessListId,
    position: Position,
    /// Whether the caller can open it.
    is_readable: bool,
}

/// Every team space of the workspace in its order, hidden ones included. Nothing of them goes in an
/// answer.
async fn team_spaces(tx: &mut WorkspaceTx) -> Result<Vec<Placed>, DbError> {
    let sql = concat!(
        readable_cte!(),
        "SELECT s.id, dl.id, s.position, dl.id IN (SELECT id FROM readable)
           FROM spaces s
           JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
          WHERE s.workspace_id = $1 AND s.kind = 'team' ORDER BY s.position"
    );
    let rows: Vec<(Uuid, Uuid, String, bool)> =
        as_reader(sql, tx.scope()).fetch_all(tx.conn()).await?;
    let placed = rows.into_iter().map(|(id, list, position, is_readable)| {
        Ok(Placed {
            id: SpaceId(id),
            list: AccessListId(list),
            position: decode(position)?,
            is_readable,
        })
    });
    placed.collect()
}

/// The position of a new team space, behind all others.
pub(super) async fn last_position(tx: &mut WorkspaceTx) -> Result<Position, DbError> {
    let spaces = team_spaces(tx).await?;
    Ok(between(spaces.last().map(|space| &space.position), None)?)
}

/// Where `order` is among `others`: how many of them come before it.
fn index_in(others: &[Placed], order: SpaceOrder) -> Result<usize, Refusal> {
    let find = |id: SpaceId| {
        let found = others
            .iter()
            .position(|other| other.id == id && other.is_readable);
        found.ok_or(NO_NEIGHBOUR)
    };
    match order {
        SpaceOrder::First => Ok(0),
        SpaceOrder::Last => Ok(others.len()),
        SpaceOrder::Before { space_id } => find(space_id),
        SpaceOrder::After { space_id } => Ok(find(space_id)? + 1),
    }
}

/// Moves a team space among the others, and announces every space whose position changes.
pub(super) async fn reorder(
    tx: &mut WorkspaceTx,
    space: &LockedSpace,
    order: SpaceOrder,
) -> Result<(), DbError> {
    space.belongs_to(tx)?;
    let (moved, mut others): (Vec<_>, Vec<_>) = team_spaces(tx)
        .await?
        .into_iter()
        .partition(|other| other.id == space.space_id());
    let index = index_in(&others, order)?;
    let (before, after) = others.split_at(index);
    let before = before.last().map(|other| &other.position);
    let after = after.first().map(|other| &other.position);
    let position = between(before, after)?;
    let changed: Vec<Placed> = if position.as_str().len() <= LONGEST {
        let moved = moved.into_iter();
        let placed = moved.map(|space| Placed {
            position: position.clone(),
            ..space
        });
        placed.collect()
    } else {
        // Behind all that there are now: the index is checked row by row, so no new position may be
        // one that another space still has.
        let all = moved.iter().chain(&others);
        let mut last = all.map(|space| &space.position).max().cloned();
        others.splice(index..index, moved);
        let mut renumbered = Vec::new();
        for space in others {
            let position = between(last.as_ref(), None)?;
            last = Some(position.clone());
            renumbered.push(Placed { position, ..space });
        }
        renumbered
    };
    store(tx, &changed).await
}

async fn store(tx: &mut WorkspaceTx, changed: &[Placed]) -> Result<(), DbError> {
    let ids: Vec<Uuid> = changed.iter().map(|space| space.id.0).collect();
    let positions: Vec<&str> = changed
        .iter()
        .map(|space| space.position.as_str())
        .collect();
    sqlx::query(
        "UPDATE spaces s SET position = placed.position
           FROM unnest($2::uuid[], $3::text[]) AS placed (id, position)
          WHERE s.workspace_id = $1 AND s.id = placed.id",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(ids)
    .bind(positions)
    .execute(tx.conn())
    .await?;
    for space in changed {
        tx.signal(WorkspaceSignal::SpacesChanged(space.list));
    }
    Ok(())
}
