//! Who makes workspaces, and how many.
//!
//! An admin of the server makes as many as they like. Everybody else does if [`WorkspaceMakers`] says so, up to
//! `instance_settings.workspaces_per_person`. What counts for that is who made a workspace, and not who owns it: it
//! goes on counting when somebody else becomes its owner, and when whoever made it leaves.
//!
//! Only somebody whom the admins of the server have let in as more than a guest makes any. Otherwise whoever has
//! reached the limit would invite a made-up address to a workspace of their own, and go on as that one. There are
//! three ways to have been let in, and `users.let_in` keeps it:
//!
//! - an admin of the server made the workspace in which they are, or were, a member;
//! - a rule for a group of the sign-in provider made them a member, because an admin writes those rules;
//! - they came through the provider by themselves, where everybody may, and no rule made only a guest of them.
//!
//! It says how somebody was let in, and not where they are now. So it stays when they leave, are removed, are taken out
//! by a rule that follows its group, or disconnect from the provider: whoever was a member once has been let in, and a
//! guest does not become more by losing even that.

use std::sync::Arc;

use sqlx::PgConnection;
use zettel_api::{
    ApiErrorCode, InstanceRole, Made, NewWorkspace, NewWorkspaces, UserId, WorkspaceId,
    WorkspaceRole, WorkspaceSlug, WorkspaceSummary,
};

use crate::codec::decode;
use crate::identity::locks::lock_enabled;
use crate::principal::role_now;
use crate::write::retry;
use crate::{Constraint, Db, DbError, Refusal, SessionPrincipal};

/// Who makes workspaces, besides the admins of the server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum WorkspaceMakers {
    /// Everybody whom the admins of the server have let in as more than a guest.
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

    /// For somebody whom the admins of the server have not let in as more than a guest.
    pub const WORKSPACES_NOT_LET_IN: Self = Self::new(
        ApiErrorCode::WorkspacesNotLetIn,
        "only somebody whom the admins of this server let in as a member can make a workspace",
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

/// Who gives somebody a role in a workspace.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LetInBy {
    /// Somebody in the workspace, or whoever makes it.
    People,
    /// A rule for a group of the sign-in provider.
    Rule,
}

/// Keeps whether this role means that the admins of the server have let `user` in. Call it wherever somebody gets a
/// role in a workspace, in the transaction that gives it.
pub(crate) async fn keep_let_in(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    user: UserId,
    (role, by): (WorkspaceRole, LetInBy),
) -> Result<(), DbError> {
    let is_member = role > WorkspaceRole::Guest;
    let statement = match (is_member, by) {
        // Whatever let them in before is not taken away by a guest's invite.
        (false, LetInBy::People) => return Ok(()),
        (false, LetInBy::Rule) => {
            sqlx::query("UPDATE users SET let_in = NULL WHERE id = $1 AND let_in = 'by_provider'")
        }
        (true, LetInBy::Rule) => sqlx::query(
            "UPDATE users SET let_in = 'as_member'
              WHERE id = $1 AND let_in IS DISTINCT FROM 'as_member'",
        ),
        (true, LetInBy::People) => sqlx::query(
            "UPDATE users u SET let_in = 'as_member' FROM workspaces w
              WHERE u.id = $1 AND u.let_in IS DISTINCT FROM 'as_member'
                AND w.id = $2 AND w.made_by_admin",
        ),
    };
    let statement = statement.bind(user.0);
    let statement = match (is_member, by) {
        (true, LetInBy::People) => statement.bind(workspace.0),
        (_, LetInBy::Rule) | (false, LetInBy::People) => statement,
    };
    statement.execute(conn).await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Person {
    limit: i32,
    is_reached: bool,
    is_let_in: bool,
}

/// A workspace that was deleted counts until the bytes of its files are gone, which begins at once. Otherwise somebody
/// who fills one, deletes it and makes the next would have more on the disk than all of theirs may have. The bytes
/// outlive the row of the workspace, and then only the server's log knows who made it.
async fn right_of_a_person(
    conn: &mut PgConnection,
    user: UserId,
) -> Result<NewWorkspaces, DbError> {
    let person: Person = sqlx::query_as(
        "SELECT s.workspaces_per_person AS limit, u.let_in IS NOT NULL AS is_let_in,
                s.workspaces_per_person <= (
                  SELECT count(*) FROM workspaces w
                   WHERE w.created_by = u.id
                     AND (w.deleted_at IS NULL
                          OR EXISTS (SELECT 1 FROM blobs b WHERE b.workspace_id = w.id)
                          OR EXISTS (SELECT 1 FROM dropped_blobs d WHERE d.workspace_id = w.id))
                ) + (
                  SELECT count(*) FROM instance_audit_log l
                   WHERE l.actor_id = u.id AND l.action = 'workspace_created'
                     AND EXISTS (SELECT 1 FROM dropped_blobs d WHERE d.workspace_id = l.subject_id)
                     AND NOT EXISTS (SELECT 1 FROM workspaces w WHERE w.id = l.subject_id)
                ) AS is_reached
           FROM instance_settings s, users u WHERE u.id = $1",
    )
    .bind(user.0)
    .fetch_optional(conn)
    .await?
    .ok_or(Refusal::SIGN_IN_FIRST)?;
    Ok(match person {
        Person {
            is_let_in: false, ..
        } => NewWorkspaces::NotLetIn,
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
    /// [`Refusal::WORKSPACES_BY_ADMINS`] or [`Refusal::WORKSPACES_NOT_LET_IN`]. Otherwise fails if a query fails.
    pub async fn makes_workspaces(&self, person: &SessionPrincipal) -> Result<(), DbError> {
        let mut conn = self.pool.acquire().await?;
        let (user, role) = (person.user_id(), person.instance_role());
        match self.new_workspaces.right_of(&mut conn, user, role).await? {
            NewWorkspaces::Allowed | NewWorkspaces::LimitReached { .. } => Ok(()),
            NewWorkspaces::OnlyAdmins => Err(Refusal::WORKSPACES_BY_ADMINS.into()),
            NewWorkspaces::NotLetIn => Err(Refusal::WORKSPACES_NOT_LET_IN.into()),
        }
    }

    /// Makes a workspace, whose first owner is `person`.
    ///
    /// # Errors
    ///
    /// - [`Refusal::SIGN_IN_FIRST`] if the session has ended meanwhile, or the account is disabled.
    /// - [`Refusal::WORKSPACES_BY_ADMINS`] if only admins make workspaces here, and `person` is none any more.
    /// - [`Refusal::WORKSPACES_NOT_LET_IN`] if the admins have not let them in.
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
        if role != InstanceRole::Admin && self.is_reserved(tx.conn(), &new.slug).await? {
            return Err(Constraint::SlugTaken.refusal().into());
        }
        let tx = tx
            .new_workspace(&new.name, &new.slug, (owner, role))
            .await?;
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

    /// Whether a rule names the address, in the settings or set in the browser.
    async fn is_reserved(
        &self,
        conn: &mut PgConnection,
        slug: &WorkspaceSlug,
    ) -> Result<bool, DbError> {
        if self.new_workspaces.reserved.contains(slug) {
            return Ok(true);
        }
        let named = "SELECT EXISTS (SELECT 1 FROM sso_rules WHERE workspace_slug = $1)";
        let named = sqlx::query_scalar(named).bind(slug.as_str());
        Ok(named.fetch_one(conn).await?)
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
            NewWorkspaces::NotLetIn => Err(Refusal::WORKSPACES_NOT_LET_IN.into()),
            NewWorkspaces::LimitReached { limit: _ } => Err(Refusal::WORKSPACE_LIMIT.into()),
        }
    }
}
