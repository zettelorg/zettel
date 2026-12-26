//! The spaces that nobody asks for: the first one of a workspace, and a private one for each member who
//! is not a guest.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{AccessLevel, AccessListId, Grantee, SpaceId, UserId, WorkspaceId, WorkspaceRole};

use super::grants::{grant, grantees_on, store_grant, ungrant};
use super::spaces::{SpaceSeed, delete_space_row, has_pages, insert_space};
use super::{as_person, readable_cte, readers_of};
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
/// Pages in it that have lists of their own keep them. Whoever is taken off may have shut the owner out of
/// some: see [`let_in`]. If nobody is, nothing changes.
async fn give_back(
    tx: &mut WorkspaceTx,
    owner: UserId,
    space: SpaceId,
    list: AccessListId,
) -> Result<(), DbError> {
    let owner_line = Grantee::User { user_id: owner };
    let mut others = grantees_on(tx, list).await?;
    others.retain(|grantee| *grantee != owner_line);
    if others.is_empty() {
        return Ok(());
    }
    for other in others {
        let readers = readers_of(tx, other).await?;
        ungrant(tx, list, other).await?;
        tx.access_changed(readers);
        match other {
            Grantee::User { user_id } => let_in(tx, owner, space, user_id).await?,
            // Only a takeover puts anybody on such a list, and that is a person.
            Grantee::Group { .. } | Grantee::Everyone => {}
        }
    }
    tx.audit(&WorkspaceAudit::PrivateSpaceReturned { owner })
        .await
}

/// Gives `owner` full access to those restricted pages in their private space to which `by`, who had taken
/// it over, has full access. So `by` could have let them in, and they get nothing that nobody could give
/// them.
///
/// The others stay closed, and the owner does not learn of them: somebody else may have restricted a page
/// before it came into the space, below one that was moved there.
async fn let_in(
    tx: &mut WorkspaceTx,
    owner: UserId,
    space: SpaceId,
    by: UserId,
) -> Result<(), DbError> {
    let sql = concat!(
        readable_cte!(),
        "SELECT l.id FROM access_lists l JOIN readable r ON r.id = l.id
          WHERE l.workspace_id = $1 AND l.space_id = $5 AND l.page_id IS NOT NULL
            AND l.inherits_from IS NULL AND r.level = 40"
    );
    let workspace = tx.scope().workspace_id();
    let lists: Vec<(Uuid,)> = as_person(sql, workspace, by, AccessLevel::Full)
        .bind(space.0)
        .fetch_all(tx.conn())
        .await?;
    let owner = Grantee::User { user_id: owner };
    for (list,) in lists {
        grant(tx, AccessListId(list), owner, AccessLevel::Full).await?;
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
