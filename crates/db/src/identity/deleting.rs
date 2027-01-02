//! Deleting an account, by the person or by an admin of the server.
//!
//! **Nobody's work with others is lost.** What the person wrote in shared places stays as it is, with its history and its
//! comments, and is by a "Deleted person" from then on: the row of the account stays for that, and a constraint holds that
//! nothing in it says who they were. Their address is free at once.
//!
//! One transaction here ends the account, and with it every way in. What they leave behind goes afterwards, one workspace
//! after another (`tenancy/leaving.rs`): a membership of a deleted account is what is still to be done.
//!
//! The provider's list makes no new account for somebody whom it still has (`sso_disconnected`). They get one by signing in
//! there themselves, if the server lets them in.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    AccountDeletion, ApiErrorCode, DisabledBy, LeftWorkspace, UserId, WorkspaceAfter, WorkspaceId,
};

use super::admin::LAST_ADMIN;
use super::disabling::{disable_account, is_last_admin, lock_admins};
use super::locks::lock_own_account;
use crate::codec::decode;
use crate::principal::still_admin;
use crate::sso::accounts::forget_identities;
use crate::sso::is_recent;
use crate::tenancy::has_other_owners;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal, SessionPrincipal};

const OWNER_FIRST: Refusal = Refusal::new(
    ApiErrorCode::LastOwner,
    "this is the only owner of a workspace that others are in: make somebody else an owner there first",
);

const YOUR_OWN: Refusal = Refusal::new(
    ApiErrorCode::Conflict,
    "this is your own account: delete it in its settings",
);

#[derive(sqlx::FromRow)]
struct PlaceRow {
    id: Uuid,
    name: String,
    slug: String,
    is_owner: bool,
    has_others: bool,
    has_other_owners: bool,
}

impl TryFrom<PlaceRow> for LeftWorkspace {
    type Error = DbError;

    fn try_from(row: PlaceRow) -> Result<Self, DbError> {
        let after = match (row.has_others, row.is_owner && !row.has_other_owners) {
            (false, _) => WorkspaceAfter::Goes,
            (true, true) => WorkspaceAfter::NeedsOwner,
            (true, false) => WorkspaceAfter::Stays,
        };
        Ok(Self {
            id: WorkspaceId(row.id),
            name: decode(row.name)?,
            slug: decode(row.slug)?,
            after,
        })
    }
}

/// What becomes of every workspace that `user` is in, by name.
async fn places(conn: &mut PgConnection, user: UserId) -> Result<Vec<LeftWorkspace>, DbError> {
    let rows: Vec<PlaceRow> = sqlx::query_as(concat!(
        "SELECT w.id, w.name, w.slug, m.role = 'owner' AS is_owner,
                EXISTS (SELECT 1 FROM memberships o JOIN users a ON a.id = o.user_id
                         WHERE o.workspace_id = w.id AND o.user_id <> $1 AND a.deleted_at IS NULL) AS has_others, ",
        has_other_owners!("w.id", "$1"),
        " AS has_other_owners
           FROM memberships m JOIN workspaces w ON w.id = m.workspace_id AND w.deleted_at IS NULL
          WHERE m.user_id = $1 ORDER BY lower(w.name), w.id"
    ))
    .bind(user.0)
    .fetch_all(conn)
    .await?;
    rows.into_iter().map(LeftWorkspace::try_from).collect()
}

/// Ends the account, whose row is locked, in the name of `by`. The caller holds the lock for admins and has found out that
/// `by` may do this.
///
/// Whether somebody else owns a workspace is read without its lock. If its other owner leaves at this very moment, the
/// account stays in it, empty and disabled, until there is another one.
async fn delete_account(tx: &mut WriteTx, user: UserId, by: UserId) -> Result<(), DbError> {
    if is_last_admin(tx.conn(), user).await? {
        return Err(LAST_ADMIN.into());
    }
    let places = places(tx.conn(), user).await?;
    if places
        .iter()
        .any(|it| it.after == WorkspaceAfter::NeedsOwner)
    {
        return Err(OWNER_FIRST.into());
    }
    disable_account(tx, user, DisabledBy::Admin).await?;
    forget_identities(tx.conn(), user).await?;
    for sql in [
        // Of somebody whom the list does not have, nothing stays that says who they are at the provider.
        "DELETE FROM sso_disconnected d
          WHERE d.user_id = $1 AND NOT EXISTS (
            SELECT 1 FROM scim_people p WHERE p.issuer = d.issuer AND p.subject = d.subject AND p.is_listed)",
        "DELETE FROM sso_given_up WHERE user_id = $1",
        // Whoever made it has mostly written the name of its person on it.
        "DELETE FROM invites WHERE accepted_by = $1",
        "UPDATE users SET deleted_at = now(), email = id::text || '@deleted.invalid', display_name = 'Deleted person',
                password_hash = NULL, instance_role = 'user', let_in = NULL
          WHERE id = $1",
    ] {
        sqlx::query(sql).bind(user.0).execute(tx.conn()).await?;
    }
    InstanceAudit::UserDeleted { user }
        .record(tx.conn(), Actor::Account(by))
        .await
}

/// Locks the account. `false` if there is none, or none any more.
async fn lock_there(conn: &mut PgConnection, user: UserId) -> Result<bool, DbError> {
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
    )
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    Ok(found.is_some())
}

impl Db {
    /// What becomes of the workspaces that somebody is in if they delete their account now.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn own_deletion(
        &self,
        caller: &SessionPrincipal,
    ) -> Result<AccountDeletion, DbError> {
        let mut conn = self.pool.acquire().await?;
        let workspaces = places(&mut conn, caller.user_id()).await?;
        Ok(AccountDeletion { workspaces })
    }

    /// The same for an admin of the server. Those that go on without the person are left out: an admin need not know who is
    /// in which workspace.
    ///
    /// # Errors
    ///
    /// `not_found` if there is no such account. Otherwise fails if a query fails.
    pub async fn deletion_of(
        &self,
        _: &InstanceAdmin,
        user: UserId,
    ) -> Result<AccountDeletion, DbError> {
        let mut conn = self.pool.acquire().await?;
        let is_there: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM users WHERE id = $1 AND deleted_at IS NULL)",
        )
        .bind(user.0)
        .fetch_one(&mut *conn)
        .await?;
        if !is_there {
            return Err(Refusal::NO_ACCOUNT.into());
        }
        let mut workspaces = places(&mut conn, user).await?;
        workspaces.retain(|it| it.after != WorkspaceAfter::Stays);
        Ok(AccountDeletion { workspaces })
    }

    /// Deletes the account of whoever calls. All of their sessions end, this one too.
    ///
    /// # Errors
    ///
    /// `unauthenticated` if the session has ended meanwhile, `reauthenticate` if the person has not proven recently who they
    /// are, `last_admin` if no enabled admin would be left, and `last_owner` if a workspace with others in it would have no
    /// owner. Otherwise fails if a query fails.
    pub async fn delete_own_account(&self, caller: &SessionPrincipal) -> Result<(), DbError> {
        let deleted = retry(|| self.delete_own_account_once(caller)).await;
        // Also if nobody knows whether it was stored.
        self.dropped.notify_one();
        deleted
    }

    async fn delete_own_account_once(&self, caller: &SessionPrincipal) -> Result<(), DbError> {
        let mut tx = self.write(caller).await?;
        lock_admins(tx.conn()).await?;
        lock_own_account(tx.conn(), caller).await?;
        if !is_recent(tx.conn(), caller).await? {
            return Err(Refusal::REAUTHENTICATE.into());
        }
        delete_account(&mut tx, caller.user_id(), caller.user_id()).await?;
        tx.commit().await
    }

    /// Deletes the account of somebody else, which may be disabled.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more, `not_found` if there is no such account, `conflict` for the admin's own.
    /// Otherwise as [`Db::delete_own_account`].
    pub async fn delete_user(&self, admin: &InstanceAdmin, user: UserId) -> Result<(), DbError> {
        let deleted = retry(|| self.delete_user_once(admin, user)).await;
        self.dropped.notify_one();
        deleted
    }

    async fn delete_user_once(&self, admin: &InstanceAdmin, user: UserId) -> Result<(), DbError> {
        let mut tx = self.write(admin).await?;
        lock_admins(tx.conn()).await?;
        let is_there = lock_there(tx.conn(), user).await?;
        still_admin(tx.conn(), admin).await?;
        if !is_there {
            return Err(Refusal::NO_ACCOUNT.into());
        }
        if user == admin.user_id() {
            return Err(YOUR_OWN.into());
        }
        delete_account(&mut tx, user, admin.user_id()).await?;
        tx.commit().await
    }
}
