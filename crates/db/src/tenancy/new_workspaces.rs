//! Who makes workspaces, and how many.
//!
//! An admin of the server makes as many as they like. Everybody else does if [`WorkspaceMakers`] says so, up to
//! `instance_settings.workspaces_per_person`. What counts for that is who made a workspace, and not who owns it: it
//! goes on counting when somebody else becomes its owner, and when whoever made it leaves.
//!
//! Guests are left out, because the owner of a workspace can bring in other people. `users.let_in_as` keeps what
//! somebody was let in as: whoever has been a member somewhere makes workspaces, and so does somebody whom nobody
//! invited, as long as they are in none. An account that an invite made for a guest does not, also when the guest has
//! left.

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
    /// Every account that is not disabled, but for guests.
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

    /// For somebody who was never more than a guest.
    pub const WORKSPACES_NOT_FOR_GUESTS: Self = Self::new(
        ApiErrorCode::WorkspacesNotForGuests,
        "somebody who was only ever invited as a guest cannot make a workspace",
    );

    const WORKSPACE_LIMIT: Self = Self::new(
        ApiErrorCode::WorkspaceLimit,
        "you have made as many workspaces as one person can have here",
    );
}

impl NewWorkspaceRules {
    /// Whether `user`, who has this role now, can make another workspace.
    pub(crate) async fn right_of(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        role: InstanceRole,
    ) -> Result<NewWorkspaces, DbError> {
        match (role, self.makers) {
            (InstanceRole::Admin, _) => Ok(NewWorkspaces::Allowed),
            (InstanceRole::User, WorkspaceMakers::Admins) => Ok(NewWorkspaces::OnlyAdmins),
            (InstanceRole::User, WorkspaceMakers::Anyone) => right_of_a_person(conn, user).await,
        }
    }
}

/// Keeps that `user` is let in with this role. Call it wherever somebody gets a role in a workspace, in the
/// transaction that gives it.
///
/// Being a guest is kept only for an account that this very transaction makes: it is there because somebody
/// invited a guest. `now()` is the moment when the transaction began, for the account as well.
pub(crate) async fn keep_let_in(
    conn: &mut PgConnection,
    user: UserId,
    role: WorkspaceRole,
) -> Result<(), DbError> {
    let sql = match role {
        WorkspaceRole::Guest => {
            "UPDATE users SET let_in_as = 'guest'
              WHERE id = $1 AND let_in_as IS NULL AND created_at = now()"
        }
        WorkspaceRole::Member | WorkspaceRole::Admin | WorkspaceRole::Owner => {
            "UPDATE users SET let_in_as = 'member'
              WHERE id = $1 AND let_in_as IS DISTINCT FROM 'member'"
        }
    };
    sqlx::query(sql).bind(user.0).execute(conn).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Person {
    limit: i32,
    is_reached: bool,
    is_guest: bool,
}

/// A workspace that was deleted counts until its files are removed, which begins at once. Otherwise somebody who
/// fills one, deletes it and makes the next would have more on the disk than all of theirs may have.
async fn right_of_a_person(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<NewWorkspaces, DbError> {
    let person: Person = sqlx::query_as(
        "SELECT s.workspaces_per_person AS limit,
                s.workspaces_per_person <= (
                  SELECT count(*) FROM workspaces w
                   WHERE w.created_by = u.id
                     AND (w.deleted_at IS NULL
                          OR EXISTS (SELECT 1 FROM blobs b WHERE b.workspace_id = w.id))) AS is_reached,
                CASE u.let_in_as WHEN 'member' THEN FALSE WHEN 'guest' THEN TRUE
                     ELSE EXISTS (SELECT 1 FROM memberships m WHERE m.user_id = u.id) END AS is_guest
           FROM instance_settings s, users u WHERE u.id = $1",
    )
    .bind(user.0)
    .fetch_optional(conn)
    .await?
    .ok_or(Refusal::SIGN_IN_FIRST)?;
    Ok(match person {
        Person { is_guest: true, .. } => NewWorkspaces::NotForGuests,
        Person {
            is_reached: true,
            limit,
            ..
        } => NewWorkspaces::LimitReached {
            limit: decode(limit)?,
        },
        Person { .. } => NewWorkspaces::Allowed,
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

    /// Whether `person` makes workspaces on this server at all. That they have made as many as they may is no
    /// refusal here. [`Db::create_workspace`] asks all of it again.
    ///
    /// # Errors
    ///
    /// [`Refusal::WORKSPACES_BY_ADMINS`] or [`Refusal::WORKSPACES_NOT_FOR_GUESTS`]. Otherwise fails if a query fails.
    pub async fn makes_workspaces(&self, person: &SessionPrincipal) -> Result<(), DbError> {
        let mut conn = self.pool.acquire().await?;
        let (user, role) = (person.user_id(), person.instance_role());
        match self.new_workspaces.right_of(&mut conn, user, role).await? {
            NewWorkspaces::Allowed | NewWorkspaces::LimitReached { .. } => Ok(()),
            NewWorkspaces::OnlyAdmins => Err(Refusal::WORKSPACES_BY_ADMINS.into()),
            NewWorkspaces::NotForGuests => Err(Refusal::WORKSPACES_NOT_FOR_GUESTS.into()),
        }
    }

    /// Makes a workspace, whose first owner is `person`.
    ///
    /// # Errors
    ///
    /// - [`Refusal::SIGN_IN_FIRST`] if the session has ended meanwhile, or the account is disabled.
    /// - [`Refusal::WORKSPACES_BY_ADMINS`] if only admins make workspaces here, and `person` is none any more.
    /// - [`Refusal::WORKSPACES_NOT_FOR_GUESTS`] if they were never more than a guest.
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
            NewWorkspaces::NotForGuests => Err(Refusal::WORKSPACES_NOT_FOR_GUESTS.into()),
            NewWorkspaces::LimitReached { limit: _ } => Err(Refusal::WORKSPACE_LIMIT.into()),
        }
    }
}
