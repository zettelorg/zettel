//! Making, changing and deleting spaces. Those that nobody asks for are in `given_spaces.rs`.

use anyhow::anyhow;
use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AccessLevel, AccessListId, ApiErrorCode, Grantee, Icon, Made, NewSpace, Position, SetGrant,
    Space, SpaceAssistant, SpaceEdit, SpaceId, SpaceKind, SpaceName, UserId, WorkspaceId,
    WorkspaceRole,
};

use super::grants::{change_grant, check_grantee, commit_access, grant};
use super::space_order::{in_order_of_spaces, last_position, reorder};
use super::{account, as_reader, readable_cte, readers_of};
use crate::assistant::is_open;
use crate::codec::{decode, space_kind};
use crate::tenancy::{TokensOf, end_tokens};
use crate::tree::LockedSpace;
use crate::tree::position::sequence;
use crate::write::{WorkspaceTx, retry};
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

const PRIVATE: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a private space cannot be renamed, ordered or shared",
);

const SOMEBODYS: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "a private space cannot be deleted while its owner is in the workspace",
);

const HAS_PAGES: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this space still has pages, or there are some in its trash",
);

/// The pages were very many: see `removal.rs`.
const EMPTIED_SOON: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "the pages of this space are still being deleted: try again in a few minutes",
);

/// The spaces that somebody can open, team spaces first and in their order.
///
/// They get positions of their own, from the first one on. The stored ones do not leave the database:
/// from a gap between them somebody could work out that there are spaces that they cannot open.
const SPACES: &str = concat!(
    readable_cte!(),
    "SELECT s.id, s.kind, ",
    account!("s.owner_id"),
    " AS owner_id, s.name, s.icon, r.level, ",
    is_open!("s"),
    " AS is_open
       FROM spaces s
       JOIN access_lists dl ON dl.workspace_id = $1 AND dl.space_id = s.id AND dl.page_id IS NULL
       JOIN readable r ON r.id = dl.id
      WHERE s.workspace_id = $1
      ORDER BY ",
    in_order_of_spaces!("s")
);

#[derive(sqlx::FromRow)]
struct SpaceRow {
    id: Uuid,
    kind: String,
    owner_id: Option<Uuid>,
    name: String,
    icon: Option<String>,
    level: i16,
    is_open: bool,
}

impl SpaceRow {
    fn at(self, position: Position) -> Result<Space, DbError> {
        Ok(Space {
            id: SpaceId(self.id),
            kind: space_kind(&self.kind, self.owner_id)?,
            name: decode(self.name)?,
            icon: self.icon.map(decode).transpose()?,
            position,
            level: decode(self.level)?,
            assistant: if self.is_open {
                SpaceAssistant::Open
            } else {
                SpaceAssistant::Closed
            },
        })
    }
}

async fn spaces_of(conn: &mut PgConnection, scope: &Scope) -> Result<Vec<Space>, DbError> {
    let rows: Vec<SpaceRow> = as_reader(SPACES, scope).fetch_all(conn).await?;
    let positions = sequence(rows.len())?;
    rows.into_iter()
        .zip(positions)
        .map(|(row, position)| row.at(position))
        .collect()
}

/// One of them, for the answer to a change that keeps the caller's access.
pub(crate) async fn space_of(tx: &mut WorkspaceTx, space: SpaceId) -> Result<Space, DbError> {
    let scope = tx.scope().clone();
    let spaces = spaces_of(tx.conn(), &scope).await?;
    let found = spaces.into_iter().find(|found| found.id == space);
    found.ok_or_else(|| DbError::Internal(anyhow!("a space is gone from whoever changed it")))
}

/// What is stored of a new space.
pub(super) struct SpaceSeed<'a> {
    /// `None` for a team space.
    pub(super) owner: Option<UserId>,
    pub(super) name: &'a str,
    pub(super) icon: Option<&'a Icon>,
    pub(super) position: Position,
}

/// Stores a space with a default list, on which there is nobody yet.
pub(super) async fn insert_space(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    seed: SpaceSeed<'_>,
) -> Result<(SpaceId, AccessListId), DbError> {
    let (space, list) = (SpaceId::generate(), AccessListId::generate());
    // Nobody but its owner says that somebody else may read a private space, and that is no person either.
    let assistant = match seed.owner {
        None => SpaceAssistant::Open,
        Some(_) => SpaceAssistant::Closed,
    };
    sqlx::query(
        "WITH space AS (
           INSERT INTO spaces (workspace_id, id, kind, name, icon, owner_id, position, assistant)
           VALUES ($1, $2, CASE WHEN $6::uuid IS NULL THEN 'team' ELSE 'private' END, $4, $5, $6, $7, $8)
         ) INSERT INTO access_lists (workspace_id, id, space_id) VALUES ($1, $3, $2)",
    )
    .bind(workspace.0)
    .bind(space.0)
    .bind(list.0)
    .bind(seed.name)
    .bind(seed.icon.map(Icon::as_str))
    .bind(seed.owner.map(|owner| owner.0))
    .bind(seed.position.as_str())
    .bind(assistant.as_str())
    .execute(conn)
    .await?;
    Ok((space, list))
}

/// Whether there are only pages in a space that were deleted, and will be gone soon.
async fn is_being_emptied(tx: &mut WorkspaceTx, space: SpaceId) -> Result<bool, DbError> {
    let sql = "SELECT NOT EXISTS (
                 SELECT 1 FROM pages p JOIN access_lists l ON l.workspace_id = $1 AND l.id = p.access_list_id
                  WHERE p.workspace_id = $1 AND p.space_id = $2 AND l.deleted_at IS NULL)";
    Ok(sqlx::query_scalar(sql)
        .bind(tx.scope().workspace_id().0)
        .bind(space.0)
        .fetch_one(tx.conn())
        .await?)
}

/// Whether there is any page in a space, in the trash or not.
pub(super) async fn has_pages(tx: &mut WorkspaceTx, space: SpaceId) -> Result<bool, DbError> {
    let sql = "SELECT EXISTS (SELECT 1 FROM pages WHERE workspace_id = $1 AND space_id = $2)";
    Ok(sqlx::query_scalar(sql)
        .bind(tx.scope().workspace_id().0)
        .bind(space.0)
        .fetch_one(tx.conn())
        .await?)
}

/// Deletes an empty space, with its access and the API tokens that may only go into it, and returns its
/// name.
pub(super) async fn delete_space_row(
    tx: &mut WorkspaceTx,
    space: SpaceId,
    list: AccessListId,
) -> Result<SpaceName, DbError> {
    let workspace = tx.scope().workspace_id();
    end_tokens(tx, TokensOf::Space(space)).await?;
    let deleted = "DELETE FROM spaces WHERE workspace_id = $1 AND id = $2 RETURNING name";
    let name: String = sqlx::query_scalar(deleted)
        .bind(workspace.0)
        .bind(space.0)
        .fetch_one(tx.conn())
        .await?;
    tx.signal(WorkspaceSignal::SpacesChanged(list));
    tx.access_changed(Readers::Of(vec![list]));
    decode(name)
}

/// Refuses what cannot be done with a private space. The caller can open it, so this tells them nothing.
fn team_only(space: &LockedSpace) -> Result<(), Refusal> {
    match space.kind() {
        SpaceKind::Team => Ok(()),
        SpaceKind::Private { .. } => Err(PRIVATE),
    }
}

/// Refuses to delete what belongs to somebody. A private space whose owner has left is only there because
/// of its pages, and whoever took it over may clear it away.
fn nobodys(space: &LockedSpace) -> Result<(), Refusal> {
    match space.kind() {
        SpaceKind::Team | SpaceKind::Private { owner: None } => Ok(()),
        SpaceKind::Private { owner: Some(_) } => Err(SOMEBODYS),
    }
}

impl Db {
    /// The spaces that the caller can open, team spaces first, in their order.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn spaces(&self, scope: &Scope) -> Result<Vec<Space>, DbError> {
        let mut conn = self.pool.acquire().await?;
        spaces_of(&mut conn, scope).await
    }

    /// Makes a team space behind the others. The caller has full access to it.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin. Otherwise fails if a query fails.
    pub async fn create_space(&self, scope: &Scope, new: &NewSpace) -> Result<Space, DbError> {
        retry(|| self.create_space_once(scope, new)).await
    }

    async fn create_space_once(&self, scope: &Scope, new: &NewSpace) -> Result<Space, DbError> {
        let mut tx = self.write_in(scope).await?;
        tx.require(WorkspaceRole::Admin)?;
        let seed = SpaceSeed {
            owner: None,
            name: new.name.as_str(),
            icon: new.icon.as_ref(),
            position: last_position(&mut tx).await?,
        };
        let (space, list) = insert_space(tx.conn(), scope.workspace_id(), seed).await?;
        let creator = Grantee::User {
            user_id: scope.user_id(),
        };
        grant(&mut tx, list, creator, AccessLevel::Full).await?;
        if let Some(level) = new.everyone {
            grant(&mut tx, list, Grantee::Everyone, level).await?;
        }
        let name = &new.name;
        tx.audit(&WorkspaceAudit::SpaceCreated { space, name })
            .await?;
        tx.tell_made(Made::Space { space_id: space });
        tx.tell_new_space(name, new.everyone, list).await?;
        let made = space_of(&mut tx, space).await?;
        tx.signal(WorkspaceSignal::SpacesChanged(list));
        tx.access_changed(Readers::People(vec![scope.user_id()]));
        if new.everyone.is_some() {
            tx.access_changed(Readers::Everyone);
        }
        tx.commit().await?;
        Ok(made)
    }

    /// Renames a space, changes its icon, or moves it among the others.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] or [`Refusal::LEVEL_TOO_LOW`] below full access. `conflict` for the name and
    /// the place of a private space, `bad_request` if `before` or `after` names a space that is not among
    /// those the caller can open. Otherwise fails if a query fails.
    pub async fn edit_space(
        &self,
        scope: &Scope,
        space: SpaceId,
        edit: &SpaceEdit,
    ) -> Result<Space, DbError> {
        retry(|| self.edit_space_once(scope, space, edit)).await
    }

    async fn edit_space_once(
        &self,
        scope: &Scope,
        space: SpaceId,
        edit: &SpaceEdit,
    ) -> Result<Space, DbError> {
        let mut tx = self.write_in(scope).await?;
        let space = tx.space(space, AccessLevel::Full).await?;
        // With the name that it has had.
        tx.tell_writing(space.space_id(), None).await?;
        match edit {
            SpaceEdit::Rename { name } => {
                team_only(&space)?;
                rename(&mut tx, &space, name).await?;
                let space = space.space_id();
                tx.audit(&WorkspaceAudit::SpaceRenamed { space, to: name })
                    .await?;
            }
            SpaceEdit::SetIcon { icon } => set_icon(&mut tx, &space, Some(icon)).await?,
            SpaceEdit::ClearIcon => set_icon(&mut tx, &space, None).await?,
            SpaceEdit::Reorder { order } => {
                team_only(&space)?;
                reorder(&mut tx, &space, *order).await?;
            }
        }
        let changed = space_of(&mut tx, space.space_id()).await?;
        tx.commit().await?;
        Ok(changed)
    }

    /// Deletes a space without pages, and ends the API tokens that may only go into it.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] or [`Refusal::LEVEL_TOO_LOW`] below full access, `conflict` for a private
    /// space whose owner is still in the workspace and for one that has pages, those in the trash and those
    /// the caller cannot see included.
    /// Otherwise fails if a query fails.
    pub async fn delete_space(&self, scope: &Scope, space: SpaceId) -> Result<(), DbError> {
        retry(|| self.delete_space_once(scope, space)).await
    }

    async fn delete_space_once(&self, scope: &Scope, space: SpaceId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let space = tx.space(space, AccessLevel::Full).await?;
        nobodys(&space)?;
        if has_pages(&mut tx, space.space_id()).await? {
            let is_soon = is_being_emptied(&mut tx, space.space_id()).await?;
            return Err(if is_soon { EMPTIED_SOON } else { HAS_PAGES }.into());
        }
        tx.tell_space_gone(space.space_id(), space.access_list_id())
            .await?;
        let name = delete_space_row(&mut tx, space.space_id(), space.access_list_id()).await?;
        let entry = WorkspaceAudit::SpaceDeleted {
            space: space.space_id(),
            name: &name,
        };
        tx.audit(&entry).await?;
        tx.commit().await
    }

    /// Gives somebody access to a team space, changes their level, or takes it away.
    ///
    /// # Errors
    ///
    /// [`Refusal::NO_SPACE`] or [`Refusal::LEVEL_TOO_LOW`] below full access. `conflict` for a private
    /// space and for full access for a guest, `not_found` for somebody who is not in the workspace,
    /// `last_full_access` if nobody would have full access. Otherwise fails if a query fails.
    pub async fn set_space_grant(
        &self,
        scope: &Scope,
        space: SpaceId,
        wish: SetGrant,
    ) -> Result<(), DbError> {
        retry(|| self.set_space_grant_once(scope, space, wish)).await
    }

    async fn set_space_grant_once(
        &self,
        scope: &Scope,
        space: SpaceId,
        wish: SetGrant,
    ) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let space = tx.space(space, AccessLevel::Full).await?;
        team_only(&space)?;
        check_grantee(&mut tx, wish).await?;
        let list = space.access_list_id();
        let before = tx.look_at_space(space.space_id()).await?;
        let before = tx.look_at_share(before, list, wish.grantee).await?;
        change_grant(&mut tx, list, wish).await?;
        tx.tell_share(before, list, wish.grantee).await?;
        let entry = WorkspaceAudit::SpaceAccessChanged {
            space: space.space_id(),
        };
        tx.audit(&entry).await?;
        let readers = readers_of(&mut tx, wish.grantee).await?;
        commit_access(tx, list, readers).await
    }
}

async fn rename(
    tx: &mut WorkspaceTx,
    space: &LockedSpace,
    name: &SpaceName,
) -> Result<(), DbError> {
    space.belongs_to(tx)?;
    sqlx::query("UPDATE spaces SET name = $3 WHERE workspace_id = $1 AND id = $2")
        .bind(tx.scope().workspace_id().0)
        .bind(space.space_id().0)
        .bind(name.as_str())
        .execute(tx.conn())
        .await?;
    tx.signal(WorkspaceSignal::SpacesChanged(space.access_list_id()));
    Ok(())
}

async fn set_icon(
    tx: &mut WorkspaceTx,
    space: &LockedSpace,
    icon: Option<&Icon>,
) -> Result<(), DbError> {
    space.belongs_to(tx)?;
    sqlx::query("UPDATE spaces SET icon = $3 WHERE workspace_id = $1 AND id = $2")
        .bind(tx.scope().workspace_id().0)
        .bind(space.space_id().0)
        .bind(icon.map(Icon::as_str))
        .execute(tx.conn())
        .await?;
    tx.signal(WorkspaceSignal::SpacesChanged(space.access_list_id()));
    Ok(())
}
