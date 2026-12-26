//! Who is on an access list, and with which level.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, GrantChange, Grantee, SetGrant, UserId, WorkspaceId,
    WorkspaceRole,
};

use super::orphans::require_held;
use super::prune_page_invites;
use crate::tenancy::{NO_GROUP, NO_MEMBER};
use crate::write::WorkspaceTx;
use crate::{DbError, Refusal, WorkspaceSignal};

const GUEST_WITH_FULL_ACCESS: Refusal =
    Refusal::new(ApiErrorCode::Conflict, "a guest cannot have full access");

/// The two columns that say who a grant is for.
fn columns(to: Grantee) -> (Option<Uuid>, Option<Uuid>) {
    match to {
        Grantee::Everyone => (None, None),
        Grantee::User { user_id } => (Some(user_id.0), None),
        Grantee::Group { group_id } => (None, Some(group_id.0)),
    }
}

/// Puts somebody on a list, or changes the level they have there. `by` is who did it.
pub(super) async fn store_grant(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    list: AccessListId,
    (to, level): (Grantee, AccessLevel),
    by: UserId,
) -> Result<(), DbError> {
    let (user, group) = columns(to);
    sqlx::query(
        "INSERT INTO access_grants (workspace_id, access_list_id, user_id, group_id, level, granted_by)
         VALUES ($1, $2, $3, $4, $5, $6)
         ON CONFLICT (access_list_id, user_id, group_id, workspace_id)
         DO UPDATE SET level = EXCLUDED.level, granted_by = EXCLUDED.granted_by, granted_at = now()",
    )
    .bind(workspace.0)
    .bind(list.0)
    .bind(user)
    .bind(group)
    .bind(level.as_i16())
    .bind(by.0)
    .execute(conn)
    .await?;
    Ok(())
}

/// The same in the name of whoever the transaction belongs to.
pub(super) async fn grant(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    to: Grantee,
    level: AccessLevel,
) -> Result<(), DbError> {
    let (workspace, by) = (tx.scope().workspace_id(), tx.scope().user_id());
    store_grant(tx.conn(), workspace, list, (to, level), by).await
}

/// Takes somebody off a list, if they are on it.
pub(super) async fn ungrant(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    from: Grantee,
) -> Result<(), DbError> {
    let (user, group) = columns(from);
    sqlx::query(
        "DELETE FROM access_grants
          WHERE workspace_id = $1 AND access_list_id = $2
            AND user_id IS NOT DISTINCT FROM $3 AND group_id IS NOT DISTINCT FROM $4",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(list.0)
    .bind(user)
    .bind(group)
    .execute(tx.conn())
    .await?;
    Ok(())
}

/// Does what somebody asked for, on one list. Call [`check_grantee`] first.
pub(super) async fn change_grant(
    tx: &mut WorkspaceTx,
    list: AccessListId,
    wish: SetGrant,
) -> Result<(), DbError> {
    match wish.change {
        GrantChange::Set { level } => grant(tx, list, wish.grantee, level).await,
        GrantChange::Remove => ungrant(tx, list, wish.grantee).await,
    }
}

/// Refuses a person or a group that is not in the workspace, whatever is to be done with them, and full
/// access for a guest, who would never have it.
pub(super) async fn check_grantee(tx: &mut WorkspaceTx, wish: SetGrant) -> Result<(), DbError> {
    match wish.grantee {
        Grantee::Everyone => Ok(()),
        Grantee::User { user_id } => {
            let role = tx.role_of(user_id).await?.ok_or(NO_MEMBER)?;
            let full = GrantChange::Set {
                level: AccessLevel::Full,
            };
            if role == WorkspaceRole::Guest && wish.change == full {
                return Err(GUEST_WITH_FULL_ACCESS.into());
            }
            Ok(())
        }
        Grantee::Group { group_id } => {
            let found: Option<i32> =
                sqlx::query_scalar("SELECT 1 FROM groups WHERE workspace_id = $1 AND id = $2")
                    .bind(tx.scope().workspace_id().0)
                    .bind(group_id.0)
                    .fetch_optional(tx.conn())
                    .await?;
            found.map(drop).ok_or(NO_GROUP.into())
        }
    }
}

/// The last step of every change to who can open something. `list` is the one that decides there now.
///
/// Refuses if nobody has full access any more. Otherwise ends the invites that rested on access that is
/// gone, announces that access has changed, and commits.
pub(super) async fn commit_access(mut tx: WorkspaceTx, list: AccessListId) -> Result<(), DbError> {
    require_held(&mut tx, list).await?;
    prune_page_invites(&mut tx).await?;
    tx.signal(WorkspaceSignal::AccessChanged);
    tx.commit().await
}
