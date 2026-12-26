//! Content that nobody has full access to any more, and how an admin takes it over.
//!
//! What counts is who could use full access: a member who is not a guest, by a grant to themselves, to a
//! group they are in, or to everyone. Somebody whose account is disabled counts, because that can be
//! undone.

use uuid::Uuid;
use zettel_api::{AccessListId, ApiErrorCode};

use crate::write::WorkspaceTx;
use crate::{DbError, Refusal};

const LAST_FULL_ACCESS: Refusal = Refusal::new(
    ApiErrorCode::LastFullAccess,
    "somebody has to keep full access",
);

/// The start of a statement that asks which lists somebody has full access to: `held` has their ids.
/// `$1` is the workspace.
macro_rules! held_cte {
    () => {
        "WITH RECURSIVE held AS (
           SELECT g.access_list_id AS id FROM access_grants g
            WHERE g.workspace_id = $1 AND g.level = 40
              AND ((g.user_id IS NULL AND g.group_id IS NULL)
                OR EXISTS (SELECT 1 FROM memberships m
                            WHERE m.workspace_id = $1 AND m.user_id = g.user_id AND m.role <> 'guest')
                OR EXISTS (SELECT 1 FROM group_members gm
                             JOIN memberships m ON m.workspace_id = $1 AND m.user_id = gm.user_id
                              AND m.role <> 'guest'
                            WHERE gm.workspace_id = $1 AND gm.group_id = g.group_id))
           UNION
           SELECT l.id FROM held h
             JOIN access_lists l ON l.workspace_id = $1 AND l.inherits_from = h.id
         ) "
    };
}

/// Refuses as [`LAST_FULL_ACCESS`] if nobody has full access to `list` now. For the end of a change to who
/// is on it, which is undone then.
pub(super) async fn require_held(tx: &mut WorkspaceTx, list: AccessListId) -> Result<(), DbError> {
    let is_held: Option<Uuid> =
        sqlx::query_scalar(concat!(held_cte!(), "SELECT id FROM held WHERE id = $2"))
            .bind(tx.scope().workspace_id().0)
            .bind(list.0)
            .fetch_optional(tx.conn())
            .await?;
    is_held.map(drop).ok_or(LAST_FULL_ACCESS.into())
}
