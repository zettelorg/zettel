//! Bringing what is stored in line with how the server is set up now.

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{GroupFill, PasswordSignIn, UnlinkedAccount, UserId};

use super::rules::{note_fills, store_fills};
use super::scim::end_lists_of_others;
use crate::codec::decode;
use crate::once::Unnamed;
use crate::write::retry;
use crate::{Actor, Db, DbError, InstanceAdmin, InstanceAudit};

/// The provider as the server is set up with it.
#[derive(Debug, Clone, Copy)]
pub struct Provider<'a> {
    /// Its name for itself.
    pub issuer: &'a str,
    /// Its group whose members are admins of the server.
    pub admin_group: Option<&'a str>,
    /// Its groups that fill groups of workspaces.
    pub fills: &'a [GroupFill],
    /// Whether the server asks it about people again, without them.
    pub is_asked_again: bool,
}

#[derive(sqlx::FromRow)]
pub(super) struct UnlinkedRow {
    id: Uuid,
    display_name: String,
    email: String,
}

impl TryFrom<UnlinkedRow> for UnlinkedAccount {
    type Error = DbError;

    fn try_from(row: UnlinkedRow) -> Result<Self, DbError> {
        Ok(Self {
            user_id: UserId(row.id),
            display_name: decode(row.display_name)?,
            email: decode(row.email)?,
        })
    }
}

impl Db {
    /// Call it at every start, before the server answers anybody, with the provider as it is set up
    /// now, if there is one.
    ///
    /// - What another provider or another group gave no longer makes anybody an admin.
    /// - Sessions that began at another provider end: it can no longer end them itself.
    /// - The groups that the provider fills cannot be renamed, deleted or added to from now on, and all others can.
    /// - With [`PasswordSignIn::Admins`], sessions that began with a password end for everyone whose
    ///   password no longer signs them in. Otherwise the setting would only count once they expire.
    ///
    /// - What it could have asked another provider with is forgotten, and all of it if it asks none.
    /// - The list of another provider goes, with the secret that it was written with.
    ///
    /// Nobody listens yet, so nothing is announced. Run a second time, it changes nothing.
    ///
    /// Returns the enabled accounts that cannot sign in the usual ways: their password no longer
    /// does, and they are not connected to the provider. Nobody with [`PasswordSignIn::Everyone`].
    ///
    /// # Errors
    ///
    /// Fails if a query fails, and has changed nothing then.
    pub async fn settle_sso(
        &self,
        provider: Option<Provider<'_>>,
        policy: PasswordSignIn,
    ) -> Result<Vec<UnlinkedAccount>, DbError> {
        // The server before this one may still be running, and lock the same rows.
        retry(|| self.settle_sso_once(provider, policy)).await
    }

    async fn settle_sso_once(
        &self,
        provider: Option<Provider<'_>>,
        policy: PasswordSignIn,
    ) -> Result<Vec<UnlinkedAccount>, DbError> {
        let issuer = provider.map(|provider| provider.issuer);
        let mut tx = self.write(Unnamed::Machine).await?;
        sqlx::query(
            "DELETE FROM sessions s USING sso_sessions o
              WHERE o.session_id = s.id AND o.issuer IS DISTINCT FROM $1",
        )
        .bind(issuer)
        .execute(tx.conn())
        .await?;
        let stranded = match policy {
            PasswordSignIn::Everyone => Vec::new(),
            PasswordSignIn::Admins => {
                end_sessions_of_others(tx.conn()).await?;
                unlinked(tx.conn(), issuer).await?
            }
        };
        revoke_old_grants(tx.conn(), provider).await?;
        let asked = provider.filter(|provider| provider.is_asked_again);
        sqlx::query("DELETE FROM sso_refresh_tokens WHERE issuer IS DISTINCT FROM $1")
            .bind(asked.map(|provider| provider.issuer))
            .execute(tx.conn())
            .await?;
        if let Some(issuer) = issuer {
            end_lists_of_others(tx.conn(), issuer).await?;
        }
        store_fills(tx.conn(), provider.map_or(&[], |provider| provider.fills)).await?;
        if provider.is_some() {
            note_fills(tx.conn()).await?;
        }
        tx.commit().await?;
        Ok(stranded)
    }
}

impl Db {
    /// The enabled accounts that are not connected to the provider, without those whom another admin
    /// made an admin, by email address.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn unlinked_accounts(
        &self,
        _admin: &InstanceAdmin,
        issuer: &str,
    ) -> Result<Vec<UnlinkedAccount>, DbError> {
        let mut conn = self.pool.acquire().await?;
        unlinked(&mut conn, Some(issuer)).await
    }
}

/// One line in the log for each. The setting was changed on the machine, so that is who did it.
async fn revoke_old_grants(
    conn: &mut PgConnection,
    provider: Option<Provider<'_>>,
) -> Result<(), DbError> {
    let revoked: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE identities SET admin_group = NULL
          WHERE admin_group IS NOT NULL
            AND (issuer IS DISTINCT FROM $1 OR admin_group IS DISTINCT FROM $2)
         RETURNING user_id",
    )
    .bind(provider.map(|provider| provider.issuer))
    .bind(provider.and_then(|provider| provider.admin_group))
    .fetch_all(&mut *conn)
    .await?;
    for user in revoked {
        let entry = InstanceAudit::SsoAdminRevoked { user: UserId(user) };
        entry.record(&mut *conn, Actor::CommandLine).await?;
    }
    Ok(())
}

async fn end_sessions_of_others(conn: &mut PgConnection) -> Result<(), DbError> {
    sqlx::query(
        "DELETE FROM sessions s USING users u
          WHERE u.id = s.user_id AND u.instance_role <> 'admin'
            AND NOT EXISTS (SELECT 1 FROM sso_sessions o WHERE o.session_id = s.id)",
    )
    .execute(conn)
    .await?;
    Ok(())
}

async fn unlinked(
    conn: &mut PgConnection,
    issuer: Option<&str>,
) -> Result<Vec<UnlinkedAccount>, DbError> {
    let rows: Vec<UnlinkedRow> = sqlx::query_as(
        "SELECT u.id, u.display_name, u.email FROM users u
          WHERE u.disabled_at IS NULL AND u.instance_role <> 'admin'
            AND NOT EXISTS (SELECT 1 FROM identities i WHERE i.user_id = u.id AND i.issuer = $1)
          ORDER BY u.email",
    )
    .bind(issuer)
    .fetch_all(conn)
    .await?;
    rows.into_iter().map(UnlinkedAccount::try_from).collect()
}
