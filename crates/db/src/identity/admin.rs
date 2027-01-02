//! What admins of the server do to accounts.

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AccountStatus, AdminUser, ApiErrorCode, AuditPage, DisabledBy, InstanceRole, PartOf,
    PasswordSignIn, UserChange, UserId,
};

use super::disabling::{disable_account, enable_account, is_last_admin, lock_admins};
use super::resets::forget_links_made_by;
use crate::audit::page;
use crate::codec::decode;
use crate::principal::still_admin;
use crate::sso::accounts::{clear_admin_grant, end_password_sessions};
use crate::sso::{distrust_token, keep_after_all, overrule_list};
use crate::tree::part;
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit, Refusal};

const NOT_YOURSELF: Refusal =
    Refusal::new(ApiErrorCode::Conflict, "you cannot do this to yourself");
pub(super) const LAST_ADMIN: Refusal = Refusal::new(
    ApiErrorCode::LastAdmin,
    "this server needs at least one enabled admin",
);

impl Refusal {
    /// For an admin of the server who names an account that does not exist.
    pub const NO_ACCOUNT: Self = Self::new(ApiErrorCode::NotFound, "no such account");
}

/// An account as it is under the lock.
struct Current {
    id: UserId,
    /// What another admin gave, and not what the provider says.
    role: InstanceRole,
    standing: Standing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Standing {
    Enabled,
    DisabledByAdmin,
    DisabledByProvider,
}

#[derive(sqlx::FromRow)]
struct UserRow {
    id: Uuid,
    email: String,
    display_name: String,
    instance_role: String,
    disabled_at: Option<OffsetDateTime>,
    disabled_by_provider: bool,
    created_at: OffsetDateTime,
    last_seen_at: Option<OffsetDateTime>,
}

impl TryFrom<UserRow> for AdminUser {
    type Error = DbError;

    fn try_from(row: UserRow) -> Result<Self, DbError> {
        Ok(Self {
            id: UserId(row.id),
            email: decode(row.email)?,
            display_name: decode(row.display_name)?,
            instance_role: decode(row.instance_role.as_str())?,
            account: match row.disabled_at {
                None => AccountStatus::Enabled,
                Some(at) => AccountStatus::Disabled {
                    at: at.into(),
                    by: if row.disabled_by_provider {
                        DisabledBy::Provider
                    } else {
                        DisabledBy::Admin
                    },
                },
            },
            created_at: row.created_at.into(),
            last_seen_at: row.last_seen_at.map(Into::into),
        })
    }
}

/// Whether the provider's group makes the account `$user` an admin, outside any session: as far as is
/// known, because this is what the provider said last. Leaving the group shows here at the next sign-in, or when the
/// server asks about them again, or when an admin takes the role away, or the person disconnects.
macro_rules! has_admin_grant {
    ($user:literal) => {
        concat!(
            "EXISTS (SELECT 1 FROM identities i WHERE i.user_id = ",
            $user,
            " AND i.admin_group IS NOT NULL)"
        )
    };
}
pub(super) use has_admin_grant;

/// Reads [`UserRow`]s.
macro_rules! select_users {
    ($which:literal) => {
        concat!(
            "SELECT u.id, u.email, u.display_name, u.disabled_at, u.disabled_by_provider,
                    u.created_at,
                    CASE WHEN u.instance_role = 'admin' THEN 'admin'
                         WHEN ",
            has_admin_grant!("u.id"),
            " THEN 'admin_by_provider'
                         ELSE 'user' END AS instance_role,
                    (SELECT max(s.last_seen_at) FROM sessions s WHERE s.user_id = u.id)
                      AS last_seen_at
               FROM users u ",
            $which
        )
    };
}

impl Db {
    /// Every account on this server, by name.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn users(&self, _: &InstanceAdmin) -> Result<Vec<AdminUser>, DbError> {
        let rows: Vec<UserRow> = sqlx::query_as(select_users!(
            "WHERE u.deleted_at IS NULL ORDER BY lower(u.display_name), u.id"
        ))
        .fetch_all(&self.pool)
        .await?;
        rows.into_iter().map(AdminUser::try_from).collect()
    }

    /// A part of the server's log, newest first.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn instance_audit(
        &self,
        _: &InstanceAdmin,
        wanted: PartOf<AuditPage>,
    ) -> Result<AuditPage, DbError> {
        let rows = sqlx::query_as(
            "SELECT l.id, l.at, l.actor_id, u.display_name AS actor_name, l.action, l.subject_id,
                    s.display_name AS subject_name, l.detail, 'session' AS via, NULL AS token_name
               FROM instance_audit_log l LEFT JOIN users u ON u.id = l.actor_id
               LEFT JOIN users s ON s.id = l.subject_id
              WHERE l.id < $1 ORDER BY l.id DESC LIMIT $2",
        )
        .bind(part::before(wanted.after.map(|entry| entry.0)))
        .bind(part::limit(wanted.limit))
        .fetch_all(&self.pool)
        .await?;
        page(rows, wanted.limit)
    }

    /// Disables or enables an account, or changes whether it is an admin. A change that is in place
    /// already does nothing, and is not logged again.
    ///
    /// - `Disable` ends the account's sessions, its open reset link and its attempts to connect to a
    ///   provider. Its API tokens and the invites it made stop while it is disabled. The public links that it
    ///   keeps end for good.
    /// - `Disable` and `RemoveAdmin` delete the open reset links that the account made for others.
    /// - `MakeAdmin` and `RemoveAdmin` also take back what the provider's group gave, until the
    ///   person signs in there again.
    /// - Nobody can make themselves an admin. Somebody who is one through the provider's group could
    ///   otherwise stay one after leaving it.
    /// - `RemoveAdmin` ends the account's sessions that began with a password, if `policy` no longer
    ///   lets it sign in with one.
    ///
    /// # Errors
    ///
    /// `forbidden` if `admin` is none any more. `not_found` for an unknown account, `conflict` for
    /// disabling oneself or making oneself an admin, `last_admin` if no enabled admin would be left.
    /// Somebody who is an admin only through the provider does not count there. Otherwise fails if a
    /// query fails.
    pub async fn change_user(
        &self,
        admin: &InstanceAdmin,
        user: UserId,
        change: UserChange,
        policy: PasswordSignIn,
    ) -> Result<AdminUser, DbError> {
        retry(|| self.change_user_once(admin, user, change, policy)).await
    }

    async fn change_user_once(
        &self,
        admin: &InstanceAdmin,
        user: UserId,
        change: UserChange,
        policy: PasswordSignIn,
    ) -> Result<AdminUser, DbError> {
        let mut tx = self.write(admin).await?;
        // First, so that two admins who remove each other take turns: the second one is none any more.
        lock_admins(tx.conn()).await?;
        let account = lock_account(tx.conn(), user).await?;
        still_admin(tx.conn(), admin).await?;
        let account = account.ok_or(Refusal::NO_ACCOUNT)?;
        match change {
            UserChange::Disable => disable(&mut tx, admin, &account).await?,
            UserChange::Enable => enable(&mut tx, admin, &account).await?,
            UserChange::MakeAdmin => make_admin(&mut tx, admin, &account).await?,
            UserChange::RemoveAdmin => remove_admin(&mut tx, admin, &account, policy).await?,
        }
        let changed = admin_user(tx.conn(), user).await?;
        tx.commit().await?;
        Ok(changed)
    }
}

/// Decides nothing: whether `admin` may know about the account is asked after this lock, too.
async fn lock_account(conn: &mut PgConnection, user: UserId) -> Result<Option<Current>, DbError> {
    let row: Option<(String, bool, bool)> = sqlx::query_as(
        "SELECT instance_role, disabled_at IS NULL, disabled_by_provider FROM users
          WHERE id = $1 AND deleted_at IS NULL FOR NO KEY UPDATE",
    )
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    row.map(|(role, is_enabled, by_provider)| {
        Ok(Current {
            id: user,
            role: decode(role.as_str())?,
            standing: match (is_enabled, by_provider) {
                (true, _) => Standing::Enabled,
                (false, true) => Standing::DisabledByProvider,
                (false, false) => Standing::DisabledByAdmin,
            },
        })
    })
    .transpose()
}

/// Refuses to lose the last enabled admin whom another admin made one.
async fn require_another_admin(conn: &mut PgConnection, account: &Current) -> Result<(), DbError> {
    if is_last_admin(conn, account.id).await? {
        return Err(LAST_ADMIN.into());
    }
    Ok(())
}

async fn disable(
    tx: &mut WriteTx,
    admin: &InstanceAdmin,
    account: &Current,
) -> Result<(), DbError> {
    let user = account.id;
    if user == admin.user_id() {
        return Err(NOT_YOURSELF.into());
    }
    if account.standing == Standing::DisabledByAdmin {
        return Ok(());
    }
    require_another_admin(tx.conn(), account).await?;
    // Also for one that the provider let go: it does not come back by itself any more.
    disable_account(tx, user, DisabledBy::Admin).await?;
    record(tx, admin, InstanceAudit::UserDisabled { user }).await
}

async fn enable(tx: &mut WriteTx, admin: &InstanceAdmin, account: &Current) -> Result<(), DbError> {
    let user = account.id;
    if account.standing == Standing::Enabled {
        return Ok(());
    }
    enable_account(tx.conn(), user).await?;
    // Their word stands against a refusal of the provider, until the person signs in there again.
    distrust_token(tx.conn(), user).await?;
    overrule_list(tx.conn(), user).await?;
    keep_after_all(tx.conn(), user).await?;
    record(tx, admin, InstanceAudit::UserEnabled { user }).await
}

async fn make_admin(
    tx: &mut WriteTx,
    admin: &InstanceAdmin,
    account: &Current,
) -> Result<(), DbError> {
    let user = account.id;
    if user == admin.user_id() {
        return Err(NOT_YOURSELF.into());
    }
    clear_admin_grant(tx.conn(), user).await?;
    if account.role == InstanceRole::Admin {
        return Ok(());
    }
    set_role(tx.conn(), user, InstanceRole::Admin).await?;
    record(tx, admin, InstanceAudit::UserMadeAdmin { user }).await
}

async fn remove_admin(
    tx: &mut WriteTx,
    admin: &InstanceAdmin,
    account: &Current,
    policy: PasswordSignIn,
) -> Result<(), DbError> {
    let user = account.id;
    require_another_admin(tx.conn(), account).await?;
    let had_grant = clear_admin_grant(tx.conn(), user).await?;
    if account.role != InstanceRole::Admin && !had_grant {
        return Ok(());
    }
    set_role(tx.conn(), user, InstanceRole::User).await?;
    match policy {
        PasswordSignIn::Everyone => {}
        PasswordSignIn::Admins => end_password_sessions(tx, user).await?,
    }
    forget_links_made_by(tx.conn(), user).await?;
    record(tx, admin, InstanceAudit::UserAdminRemoved { user }).await
}

async fn set_role(
    conn: &mut PgConnection,
    user: UserId,
    role: InstanceRole,
) -> Result<(), DbError> {
    sqlx::query("UPDATE users SET instance_role = $2 WHERE id = $1")
        .bind(user.0)
        .bind(role.as_str())
        .execute(conn)
        .await?;
    Ok(())
}

async fn record(
    tx: &mut WriteTx,
    admin: &InstanceAdmin,
    entry: InstanceAudit<'_>,
) -> Result<(), DbError> {
    entry
        .record(tx.conn(), Actor::Account(admin.user_id()))
        .await
}

async fn admin_user(conn: &mut PgConnection, user: UserId) -> Result<AdminUser, DbError> {
    let row: UserRow = sqlx::query_as(select_users!("WHERE u.id = $1"))
        .bind(user.0)
        .fetch_one(conn)
        .await?;
    row.try_into()
}
