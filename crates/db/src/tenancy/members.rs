//! The people in a workspace. Who may change what about them is in `member_rules.rs`.

use sqlx::PgConnection;
use sqlx::types::time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ApiErrorCode, Member, MemberAccount, Person, UserId, WorkspaceId, WorkspaceRole};

use super::commit_people;
use super::invites::end_invites_of;
use super::member_rules::{OtherOwners, Permit, Removed, removal, role_change};
use super::tokens::{TokensOf, end_tokens};
use crate::access::{drop_empty_private_space, give_private_space, held, stamp};
use crate::codec::decode;
use crate::public::end_links_on;
use crate::write::retry;
use crate::{Db, DbError, Readers, Refusal, Scope, WorkspaceAudit, WorkspaceSignal};

pub(crate) const NO_MEMBER: Refusal = Refusal::new(ApiErrorCode::NotFound, "no such member");

/// Members of the workspace `$1`.
macro_rules! members {
    ($more_columns:literal, $rest:literal) => {
        concat!(
            "SELECT m.user_id, u.display_name, u.email, m.role, m.joined_at,
                    u.disabled_at IS NOT NULL AS is_disabled",
            $more_columns,
            " FROM memberships m JOIN users u ON u.id = m.user_id WHERE m.workspace_id = $1 ",
            $rest
        )
    };
}

#[derive(sqlx::FromRow)]
struct MemberRow {
    user_id: Uuid,
    display_name: String,
    email: String,
    role: String,
    joined_at: OffsetDateTime,
    is_disabled: bool,
}

impl MemberRow {
    /// The member as somebody sees them who acts with the role `viewer`.
    fn seen_by(self, viewer: WorkspaceRole) -> Result<Member, DbError> {
        let account = if self.is_disabled {
            MemberAccount::Disabled
        } else {
            MemberAccount::Enabled
        };
        Ok(Member {
            user_id: UserId(self.user_id),
            display_name: decode(self.display_name)?,
            email: decode(self.email)?,
            role: decode(self.role.as_str())?,
            joined_at: self.joined_at.into(),
            account: (viewer >= WorkspaceRole::Admin).then_some(account),
        })
    }
}

/// A member who is about to be changed.
#[derive(sqlx::FromRow)]
struct TargetRow {
    #[sqlx(flatten)]
    member: MemberRow,
    has_other_owners: bool,
}

/// Somebody to show by name, from the two columns of a `LEFT JOIN`. `None` when it found nobody.
pub(crate) fn person(id: Option<Uuid>, name: Option<String>) -> Result<Option<Person>, DbError> {
    let person = |(id, name)| {
        Ok(Person {
            user_id: UserId(id),
            display_name: decode(name)?,
        })
    };
    id.zip(name).map(person).transpose()
}

/// The member `user`, as an admin sees them, and whether there is an owner besides them. Read under the
/// workspace's lock.
async fn target(
    conn: &mut PgConnection,
    workspace: WorkspaceId,
    user: UserId,
) -> Result<(Member, OtherOwners), DbError> {
    let row: Option<TargetRow> = sqlx::query_as(members!(
        ", EXISTS (
             SELECT 1 FROM memberships o JOIN users a ON a.id = o.user_id
              WHERE o.workspace_id = $1 AND o.user_id <> $2 AND o.role = 'owner'
                AND a.disabled_at IS NULL) AS has_other_owners",
        "AND m.user_id = $2"
    ))
    .bind(workspace.0)
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    let row = row.ok_or(NO_MEMBER)?;
    let others = if row.has_other_owners {
        OtherOwners::Some
    } else {
        OtherOwners::None
    };
    Ok((row.member.seen_by(WorkspaceRole::Admin)?, others))
}

impl Db {
    /// Whoever calls, to be shown to others by name.
    ///
    /// # Errors
    ///
    /// As `unauthenticated` if the account is gone. Otherwise fails if the query fails.
    pub async fn caller(&self, scope: &Scope) -> Result<Person, DbError> {
        let user = scope.user_id().0;
        let name = sqlx::query_scalar("SELECT display_name FROM users WHERE id = $1")
            .bind(user)
            .fetch_optional(&self.pool)
            .await?;
        person(Some(user), name)?.ok_or_else(|| Refusal::SIGN_IN_FIRST.into())
    }

    /// The people in the workspace, by name. Only somebody who acts as an admin sees whose account is
    /// disabled.
    ///
    /// # Errors
    ///
    /// `forbidden` for a guest. Otherwise fails if the query fails.
    pub async fn members(&self, scope: &Scope) -> Result<Vec<Member>, DbError> {
        scope.require(WorkspaceRole::Member)?;
        let rows: Vec<MemberRow> =
            sqlx::query_as(members!("", "ORDER BY lower(u.display_name), u.id"))
                .bind(scope.workspace_id().0)
                .fetch_all(&self.pool)
                .await?;
        let viewer = scope.acting_role();
        rows.into_iter().map(|row| row.seen_by(viewer)).collect()
    }

    /// Gives `user` another role. Someone who falls below admin loses the invites they made, and a guest who
    /// is one no more gets a private space.
    ///
    /// # Errors
    ///
    /// `forbidden` below admin, and for an owner's role unless an owner at a browser changes it or
    /// no owner's account is enabled. `not_found` for someone who is no member. `last_owner` if no
    /// owner would be left. Otherwise fails if a query fails.
    pub async fn change_role(
        &self,
        scope: &Scope,
        user: UserId,
        role: WorkspaceRole,
    ) -> Result<Member, DbError> {
        retry(|| self.change_role_once(scope, user, role)).await
    }

    async fn change_role_once(
        &self,
        scope: &Scope,
        user: UserId,
        to: WorkspaceRole,
    ) -> Result<Member, DbError> {
        let mut tx = self.write_in(scope).await?;
        // Before looking, so that nobody below admin learns who is a member.
        tx.require(WorkspaceRole::Admin)?;
        let workspace = scope.workspace_id();
        let (member, others) = target(tx.conn(), workspace, user).await?;
        let from = member.role;
        let actor = (tx.scope().acting_role(), tx.scope().authority());
        let permit = role_change(actor, from, to, others)?;
        if from == to {
            return Ok(member);
        }
        let before = held(&mut tx).await?;
        let person = tx.look_at_person(user).await?;
        sqlx::query("UPDATE memberships SET role = $3 WHERE workspace_id = $1 AND user_id = $2")
            .bind(workspace.0)
            .bind(user.0)
            .bind(to.as_str())
            .execute(tx.conn())
            .await?;
        // A guest never has full access, so what only they had it to is nobody's now.
        stamp(&mut tx, before, Some(user)).await?;
        if from == WorkspaceRole::Guest
            && let Some(list) = give_private_space(&mut tx, user).await?
        {
            tx.signal(WorkspaceSignal::SpacesChanged(list));
            // An admin who had taken the space over is out of it now.
            end_links_on(&mut tx, list).await?;
        }
        if to < WorkspaceRole::Admin {
            end_invites_of(tx.conn(), workspace, user).await?;
        }
        tx.tell_role(person, user, to).await?;
        let entry = match permit {
            Permit::Ordinary => WorkspaceAudit::MemberRoleChanged { user, from, to },
            Permit::Recovery => WorkspaceAudit::OwnerRecovered { user },
        };
        commit_people(tx, Some(Readers::People(vec![user])), &entry).await?;
        Ok(Member { role: to, ..member })
    }

    /// Removes `user` from the workspace, or lets the caller leave. Their API tokens for it, their
    /// places in its groups, the invites they made and what was shared with them go with the membership,
    /// and so does their private space if there is nothing in it.
    ///
    /// # Errors
    ///
    /// `forbidden` for removing someone else below admin, and for an owner below owner. `not_found`
    /// for someone who is no member. `last_owner` if no owner would be left. Otherwise fails if a
    /// query fails.
    pub async fn remove_member(&self, scope: &Scope, user: UserId) -> Result<(), DbError> {
        retry(|| self.remove_member_once(scope, user)).await
    }

    async fn remove_member_once(&self, scope: &Scope, user: UserId) -> Result<(), DbError> {
        let mut tx = self.write_in(scope).await?;
        let (who, entry) = if user == scope.user_id() {
            (Removed::Oneself, WorkspaceAudit::MemberLeft { user })
        } else {
            // Before looking, so that nobody below admin learns who is a member.
            tx.require(WorkspaceRole::Admin)?;
            (Removed::SomeoneElse, WorkspaceAudit::MemberRemoved { user })
        };
        let workspace = scope.workspace_id();
        let (member, others) = target(tx.conn(), workspace, user).await?;
        removal(tx.scope().acting_role(), who, member.role, others)?;
        end_tokens(&mut tx, TokensOf::Member(user)).await?;
        end_invites_of(tx.conn(), workspace, user).await?;
        let before = held(&mut tx).await?;
        drop_empty_private_space(&mut tx, user).await?;
        // The foreign keys delete the places in groups and what was shared with them.
        sqlx::query("DELETE FROM memberships WHERE workspace_id = $1 AND user_id = $2")
            .bind(workspace.0)
            .bind(user.0)
            .execute(tx.conn())
            .await?;
        stamp(&mut tx, before, Some(user)).await?;
        commit_people(tx, Some(Readers::People(vec![user])), &entry).await
    }
}
