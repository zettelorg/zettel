//! The spaces that nobody asks for: the first one of a workspace, and a private one for each member who
//! is not a guest.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, Grantee, SpaceId, UserId, WorkspaceId, WorkspaceRole};

use super::grants::{grant, grantees_on, store_grant, ungrant};
use super::readers_of;
use super::spaces::{SpaceSeed, delete_space_row, has_pages, insert_space};
use crate::tree::position::between;
use crate::write::WorkspaceTx;
use crate::{DbError, WorkspaceAudit};

/// Makes the first space of a new workspace, in which everyone may edit. Nobody has full access to it
/// before [`welcome`], because only a member can be on a list, and there is none yet.
pub(crate) async fn open_general(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    maker: UserId,
) -> Result<AccessListId, DbError> {
    let seed = SpaceSeed {
        owner: None,
        name: "General",
        icon: None,
        position: between(None, None)?,
    };
    let (_, list) = insert_space(conn, workspace, seed).await?;
    let everyone = (Grantee::Everyone, AccessLevel::Edit);
    store_grant(conn, workspace, list, everyone, maker).await?;
    Ok(list)
}

/// What comes with a new membership, for the member whose transaction it is. `general` is the list of the
/// first space, if the workspace is as new as the membership.
pub(crate) async fn welcome(
    tx: &mut WorkspaceTx,
    general: Option<AccessListId>,
) -> Result<(), DbError> {
    let user_id = tx.scope().user_id();
    if let Some(list) = general {
        grant(tx, list, Grantee::User { user_id }, AccessLevel::Full).await?;
    }
    if tx.scope().shown_role() > WorkspaceRole::Guest {
        give_private_space(tx, user_id).await?;
    }
    Ok(())
}

/// The private space of `member`: its id and its default list.
async fn private_space(
    tx: &mut WorkspaceTx,
    member: UserId,
) -> Result<Option<(SpaceId, AccessListId)>, DbError> {
    let found: Option<(Uuid, Uuid)> = sqlx::query_as(
        "SELECT s.id, l.id FROM spaces s
           JOIN access_lists l ON l.workspace_id = $1 AND l.space_id = s.id AND l.page_id IS NULL
          WHERE s.workspace_id = $1 AND s.owner_id = $2 AND s.kind = 'private'",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(member.0)
    .fetch_optional(tx.conn())
    .await?;
    Ok(found.map(|(space, list)| (SpaceId(space), AccessListId(list))))
}

/// Sees to it that a member has a private space which is theirs alone: makes one, or gives back the one
/// that somebody has who was a guest for a while. Returns its list if it is new.
pub(crate) async fn give_private_space(
    tx: &mut WorkspaceTx,
    member: UserId,
) -> Result<Option<AccessListId>, DbError> {
    if let Some((space, list)) = private_space(tx, member).await? {
        give_back(tx, member, space, list).await?;
        return Ok(None);
    }
    let seed = SpaceSeed {
        owner: Some(member),
        name: "Private",
        icon: None,
        // It is not in any order.
        position: between(None, None)?,
    };
    let workspace = tx.scope().workspace_id();
    let (_, list) = insert_space(tx.conn(), workspace, seed).await?;
    let member = Grantee::User { user_id: member };
    grant(tx, list, member, AccessLevel::Full).await?;
    Ok(Some(list))
}

/// Takes everybody off the default list of a private space but its owner. While they were a guest nobody
/// had full access to it, so an admin may have taken it over; and nobody could take that back, because a
/// private space cannot be shared.
///
/// Pages in it that have lists of their own keep them, and the owner has full access to those too, which
/// the admin may have shut them out of.
async fn give_back(
    tx: &mut WorkspaceTx,
    owner: UserId,
    space: SpaceId,
    list: AccessListId,
) -> Result<(), DbError> {
    let owner_line = Grantee::User { user_id: owner };
    let mut is_returned = false;
    for grantee in grantees_on(tx, list).await? {
        if grantee == owner_line {
            continue;
        }
        let readers = readers_of(tx, grantee).await?;
        ungrant(tx, list, grantee).await?;
        tx.access_changed(readers);
        is_returned = true;
    }
    let standing_alone: Vec<Uuid> = sqlx::query_scalar(
        "SELECT id FROM access_lists
          WHERE workspace_id = $1 AND space_id = $2 AND inherits_from IS NULL",
    )
    .bind(tx.scope().workspace_id().0)
    .bind(space.0)
    .fetch_all(tx.conn())
    .await?;
    for list in standing_alone {
        grant(tx, AccessListId(list), owner_line, AccessLevel::Full).await?;
    }
    if is_returned {
        tx.audit(&WorkspaceAudit::PrivateSpaceReturned { owner })
            .await?;
    }
    Ok(())
}

/// Deletes the private space of somebody who is about to leave, if nothing was ever put in it or all of
/// that is deleted for good. Call it while they are still a member: the space forgets whose it was.
pub(crate) async fn drop_empty_private_space(
    tx: &mut WorkspaceTx,
    member: UserId,
) -> Result<(), DbError> {
    let Some((space, list)) = private_space(tx, member).await? else {
        return Ok(());
    };
    if has_pages(tx, space).await? {
        Ok(())
    } else {
        delete_space_row(tx, space, list).await.map(drop)
    }
}
