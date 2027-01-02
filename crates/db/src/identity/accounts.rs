//! One's own account.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{
    DisplayName, EmailAddress, InstanceRole, Me, Offered, UserId, WorkspaceId, WorkspaceSummary,
};

use super::locks::lock_own_account;
use crate::codec::decode;
use crate::{Db, DbError, PasswordHash, Refusal, SessionPrincipal};

/// An account about to be made.
#[derive(Debug, Clone, Copy)]
pub struct NewAccount<'a> {
    pub email: &'a EmailAddress,
    pub display_name: &'a DisplayName,
    pub password_hash: &'a PasswordHash,
}

#[derive(sqlx::FromRow)]
struct AccountRow {
    email: String,
    display_name: String,
    instance_role: String,
    searched_elsewhere: bool,
}

/// A workspace somebody is in, and their role there.
#[derive(sqlx::FromRow)]
struct MembershipRow {
    id: Uuid,
    name: String,
    slug: String,
    role: String,
}

impl Db {
    /// The signed-in account and its workspaces. Whether it is an admin depends on the session too:
    /// see [`SessionPrincipal::instance_role`].
    ///
    /// # Errors
    ///
    /// Fails if a query fails, or as `unauthenticated` if the account is gone.
    pub async fn me(&self, principal: &SessionPrincipal) -> Result<Me, DbError> {
        let mut conn = self.pool.acquire().await?;
        self.me_on(&mut conn, principal).await
    }

    /// [`Db::me`] as `conn` sees it: see [`Db::account_on`].
    async fn me_on(
        &self,
        conn: &mut PgConnection,
        principal: &SessionPrincipal,
    ) -> Result<Me, DbError> {
        let role = Some(principal.instance_role());
        self.account_on(conn, principal.user_id(), role).await
    }

    /// The account as `conn` sees it, with this role. Without one it has the role that another admin gave it,
    /// which is the one it has after signing in with a password.
    ///
    /// A transaction that answers with the account reads it with this before its `COMMIT`: whoever looks after
    /// it says that the database is gone, of a change that is stored.
    pub(super) async fn account_on(
        &self,
        conn: &mut PgConnection,
        user_id: UserId,
        role: Option<InstanceRole>,
    ) -> Result<Me, DbError> {
        let row: Option<AccountRow> =
            sqlx::query_as(
            "SELECT email, display_name, instance_role,
                    coalesce((SELECT connection_id IS NOT NULL FROM meaning_models ORDER BY chosen DESC LIMIT 1), FALSE)
                      AS searched_elsewhere
               FROM users WHERE id = $1",
        )
        .bind(user_id.0)
        .fetch_optional(&mut *conn)
        .await?;
        let row = row.ok_or(Refusal::SIGN_IN_FIRST)?;
        let instance_role = match role {
            Some(role) => role,
            None => decode(row.instance_role.as_str())?,
        };
        let rules = &self.new_workspaces;
        let new_workspaces = rules.right_of(conn, user_id, instance_role).await?;
        Ok(Me {
            user_id,
            email: decode(row.email)?,
            display_name: decode(row.display_name)?,
            instance_role,
            workspaces: workspaces_of(conn, user_id).await?,
            new_workspaces,
            ai: self.ai,
            searched_elsewhere: row.searched_elsewhere && self.ai == Offered::On,
        })
    }

    /// The account that `email` signs in to, with the hash to check its password against. `None` also
    /// for one that is disabled or has no password: let [`PasswordHash::nobody`] be checked then, so
    /// that the answer takes as long.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn password_hash(
        &self,
        email: &EmailAddress,
    ) -> Result<Option<(UserId, PasswordHash)>, DbError> {
        let row: Option<(Uuid, String)> = sqlx::query_as(
            "SELECT id, password_hash FROM users
              WHERE email = $1 AND disabled_at IS NULL AND password_hash IS NOT NULL",
        )
        .bind(email.as_str())
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(id, hash)| Ok((UserId(id), decode(hash)?)))
            .transpose()
    }

    /// The hash to check somebody's current password against. `None` if the account has none.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn own_password_hash(
        &self,
        principal: &SessionPrincipal,
    ) -> Result<Option<PasswordHash>, DbError> {
        let hash: Option<Option<String>> =
            sqlx::query_scalar("SELECT password_hash FROM users WHERE id = $1")
                .bind(principal.user_id().0)
                .fetch_optional(&self.pool)
                .await?;
        hash.flatten().map(decode).transpose()
    }

    /// Changes the name that other people see.
    ///
    /// # Errors
    ///
    /// [`Refusal::SIGN_IN_FIRST`] if the session has ended meanwhile. Otherwise fails if a query
    /// fails.
    pub async fn update_profile(
        &self,
        principal: &SessionPrincipal,
        name: &DisplayName,
    ) -> Result<Me, DbError> {
        let mut tx = self.write(principal).await?;
        lock_own_account(tx.conn(), principal).await?;
        sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1")
            .bind(principal.user_id().0)
            .bind(name.as_str())
            .execute(tx.conn())
            .await?;
        let me = self.me_on(tx.conn(), principal).await?;
        tx.commit().await?;
        Ok(me)
    }
}

async fn workspaces_of(
    conn: &mut PgConnection,
    user_id: UserId,
) -> Result<Vec<WorkspaceSummary>, DbError> {
    let rows: Vec<MembershipRow> = sqlx::query_as(
        "SELECT w.id, w.name, w.slug, m.role
           FROM memberships m JOIN workspaces w ON w.id = m.workspace_id
          WHERE m.user_id = $1 ORDER BY lower(w.name), w.id",
    )
    .bind(user_id.0)
    .fetch_all(conn)
    .await?;
    rows.into_iter()
        .map(|row| {
            Ok(WorkspaceSummary {
                id: WorkspaceId(row.id),
                name: decode(row.name)?,
                slug: decode(row.slug)?,
                role: decode(row.role.as_str())?,
            })
        })
        .collect()
}

/// Stores an account that signs in with a password. The only place that does.
pub(crate) async fn insert_account(
    conn: &mut PgConnection,
    account: NewAccount<'_>,
    role: InstanceRole,
) -> Result<UserId, DbError> {
    let id = UserId::generate();
    sqlx::query(
        "INSERT INTO users (id, email, display_name, password_hash, instance_role)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id.0)
    .bind(account.email.as_str())
    .bind(account.display_name.as_str())
    .bind(account.password_hash.as_str())
    .bind(role.as_str())
    .execute(conn)
    .await?;
    Ok(id)
}
