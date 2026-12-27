//! Who makes workspaces, and how many.
//!
//! An admin of the server makes as many as they like. Everybody else does if [`WorkspaceMakers`] says so, up to
//! `instance_settings.workspaces_per_person`. What counts for that is who made a workspace, and not who owns it: it
//! goes on counting when somebody else becomes its owner, and when whoever made it leaves.

use std::sync::Arc;

use sqlx::PgConnection;
use zettel_api::{
    ApiErrorCode, InstanceRole, Made, NewWorkspace, NewWorkspaces, UserId, WorkspaceRole,
    WorkspaceSlug, WorkspaceSummary,
};

use crate::codec::decode;
use crate::identity::locks::lock_enabled;
use crate::principal::role_now;
use crate::write::retry;
use crate::{Constraint, Db, DbError, Refusal, SessionPrincipal};

/// Who makes workspaces, besides the admins of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceMakers {
    /// Every account that is not disabled, also that of somebody who is only a guest somewhere.
    #[default]
    Anyone,
    Admins,
}

/// What the server is set to, about new workspaces.
#[derive(Debug, Clone, Default)]
pub struct NewWorkspaceRules {
    pub makers: WorkspaceMakers,
    /// The addresses that groups of the sign-in provider lead to. Only an admin makes a workspace with one of them:
    /// whoever else did would get everybody in the group, and what they write.
    pub reserved: Arc<[WorkspaceSlug]>,
}

impl Refusal {
    /// For somebody who is no admin, on a server where only admins make workspaces.
    pub const WORKSPACES_BY_ADMINS: Self = Self::new(
        ApiErrorCode::WorkspacesByAdmins,
        "only an admin of this server can make a workspace",
    );

    const WORKSPACE_LIMIT: Self = Self::new(
        ApiErrorCode::WorkspaceLimit,
        "you have made as many workspaces as one person can have here",
    );
}

impl NewWorkspaceRules {
    /// Whether somebody with this role makes workspaces at all. How many is another question.
    ///
    /// # Errors
    ///
    /// [`Refusal::WORKSPACES_BY_ADMINS`] if not.
    pub fn let_in(&self, role: InstanceRole) -> Result<(), Refusal> {
        match (role, self.makers) {
            (InstanceRole::Admin, _) | (InstanceRole::User, WorkspaceMakers::Anyone) => Ok(()),
            (InstanceRole::User, WorkspaceMakers::Admins) => Err(Refusal::WORKSPACES_BY_ADMINS),
        }
    }

    /// Whether `user`, who has this role now, can make another workspace.
    pub(crate) async fn right_of(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        role: InstanceRole,
    ) -> Result<NewWorkspaces, DbError> {
        if self.let_in(role).is_err() {
            return Ok(NewWorkspaces::OnlyAdmins);
        }
        match role {
            InstanceRole::Admin => Ok(NewWorkspaces::Allowed),
            InstanceRole::User => within_the_limit(conn, user).await,
        }
    }
}

/// A workspace that was deleted counts until its files are removed, which begins at once. Otherwise somebody who
/// fills one, deletes it and makes the next would have more on the disk than all of theirs may have.
async fn within_the_limit(conn: &mut PgConnection, user: UserId) -> Result<NewWorkspaces, DbError> {
    let (limit, is_reached): (i32, bool) = sqlx::query_as(
        "SELECT s.workspaces_per_person, s.workspaces_per_person <= (
                  SELECT count(*) FROM workspaces w
                   WHERE w.created_by = $1
                     AND (w.deleted_at IS NULL
                          OR EXISTS (SELECT 1 FROM blobs b WHERE b.workspace_id = w.id)))
           FROM instance_settings s",
    )
    .bind(user.0)
    .fetch_one(conn)
    .await?;
    Ok(if is_reached {
        NewWorkspaces::LimitReached {
            limit: decode(limit)?,
        }
    } else {
        NewWorkspaces::Allowed
    })
}

impl Db {
    /// The same handle for a server that is set to other rules. By default everybody makes workspaces, and no
    /// address is reserved.
    #[must_use]
    pub fn with_new_workspaces(self, rules: NewWorkspaceRules) -> Self {
        Self {
            new_workspaces: rules,
            ..self
        }
    }

    /// What this server is set to.
    #[must_use]
    pub fn new_workspaces(&self) -> &NewWorkspaceRules {
        &self.new_workspaces
    }

    /// Makes a workspace, whose first owner is `person`.
    ///
    /// # Errors
    ///
    /// - [`Refusal::SIGN_IN_FIRST`] if the session has ended meanwhile, or the account is disabled.
    /// - [`Refusal::WORKSPACES_BY_ADMINS`] if only admins make workspaces here, and `person` is none any more.
    /// - `workspace_limit` if they have made as many as one person may have.
    /// - `slug_taken` if another workspace has the address, or it is reserved.
    ///
    /// Otherwise fails if a query fails.
    pub async fn create_workspace(
        &self,
        person: &SessionPrincipal,
        new: &NewWorkspace,
    ) -> Result<WorkspaceSummary, DbError> {
        retry(|| self.create_workspace_once(person, new)).await
    }

    async fn create_workspace_once(
        &self,
        person: &SessionPrincipal,
        new: &NewWorkspace,
    ) -> Result<WorkspaceSummary, DbError> {
        let owner = person.user_id();
        let mut tx = self.write(person).await?;
        // Waits for whoever changes admins or the limit, and not for others who make a workspace.
        sqlx::query("SELECT 1 FROM instance_settings FOR SHARE")
            .execute(tx.conn())
            .await?;
        // One workspace of a person after the other. What was made while this waited is counted below, in a
        // statement of its own: one that locks and counts would not see it.
        if !lock_enabled(tx.conn(), owner).await? {
            return Err(Refusal::SIGN_IN_FIRST.into());
        }
        let role = role_now(tx.conn(), person.session_id()).await?;
        let role = role.ok_or(Refusal::SIGN_IN_FIRST)?;
        self.require_right(tx.conn(), owner, role).await?;
        if role != InstanceRole::Admin && self.new_workspaces.reserved.contains(&new.slug) {
            return Err(Constraint::SlugTaken.refusal().into());
        }
        let tx = tx.new_workspace(&new.name, &new.slug, owner).await?;
        let mut tx = tx.join(owner, WorkspaceRole::Owner).await?;
        let created = WorkspaceSummary {
            id: tx.scope().workspace_id(),
            name: new.name.clone(),
            slug: new.slug.clone(),
            role: tx.scope().shown_role(),
        };
        tx.tell_made(Made::Workspace {
            workspace_id: created.id,
        });
        tx.commit().await?;
        Ok(created)
    }

    async fn require_right(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        role: InstanceRole,
    ) -> Result<(), DbError> {
        match self.new_workspaces.right_of(conn, user, role).await? {
            NewWorkspaces::Allowed => Ok(()),
            NewWorkspaces::OnlyAdmins => Err(Refusal::WORKSPACES_BY_ADMINS.into()),
            NewWorkspaces::LimitReached { limit: _ } => Err(Refusal::WORKSPACE_LIMIT.into()),
        }
    }
}
