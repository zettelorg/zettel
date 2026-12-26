//! Somebody at the provider, and the account they are connected to.

use std::fmt;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{DisplayName, EmailAddress, UserId};

use crate::identity::locks::lock_enabled;
use crate::{Actor, DbError, InstanceAudit};

/// Who signed in, as the provider's verified token says.
#[derive(Clone, Copy)]
pub struct ProviderPerson<'a> {
    pub issuer: &'a str,
    pub subject: &'a str,
    /// The provider's name for its own session.
    pub sid: Option<&'a str>,
    /// `None` also for one that no account can have. It is for a new account, and for people to
    /// recognize a connection by.
    pub email: Option<&'a EmailAddress>,
    /// For a new account.
    pub display_name: Option<&'a DisplayName>,
    /// Empty also when the provider says nothing about groups, or nothing that can be read: a claim
    /// that is missing never counts in somebody's favour.
    pub groups: &'a [String],
}

/// Without the claims, so that it can be logged.
impl fmt::Debug for ProviderPerson<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ProviderPerson")
            .field("issuer", &self.issuer)
            .finish_non_exhaustive()
    }
}

pub(super) enum Known {
    /// Their account, with its row locked.
    As(UserId),
    Disabled,
    Unknown,
}

impl ProviderPerson<'_> {
    async fn account(&self, conn: &mut PgConnection) -> Result<Option<UserId>, DbError> {
        let user: Option<Uuid> =
            sqlx::query_scalar("SELECT user_id FROM identities WHERE issuer = $1 AND subject = $2")
                .bind(self.issuer)
                .bind(self.subject)
                .fetch_optional(conn)
                .await?;
        Ok(user.map(UserId))
    }

    /// Finds the account and locks it. While it waited for the lock, a password reset or the person
    /// may have disconnected it, so it looks again afterwards.
    pub(super) async fn find(&self, conn: &mut PgConnection) -> Result<Known, DbError> {
        let Some(user) = self.account(conn).await? else {
            return Ok(Known::Unknown);
        };
        let is_enabled = lock_enabled(conn, user).await?;
        if self.account(conn).await? != Some(user) {
            return Ok(Known::Unknown);
        }
        Ok(if is_enabled {
            Known::As(user)
        } else {
            Known::Disabled
        })
    }

    /// Connects the person to `user`, whose row is locked or new. `false` if one of the two is
    /// connected already.
    pub(super) async fn connect(
        &self,
        conn: &mut PgConnection,
        user: UserId,
    ) -> Result<bool, DbError> {
        let added = sqlx::query(
            "INSERT INTO identities (issuer, subject, user_id, email) VALUES ($1, $2, $3, $4)
             ON CONFLICT DO NOTHING",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(user.0)
        .bind(self.email.map(EmailAddress::as_str))
        .execute(conn)
        .await?;
        Ok(added.rows_affected() == 1)
    }

    /// Writes down what the provider says now, and logs a change of what its group gives.
    pub(super) async fn update(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        admin_group: Option<&str>,
    ) -> Result<(), DbError> {
        let is_in = |group: &&str| self.groups.iter().any(|name| name == group);
        let (was_admin, is_admin): (bool, bool) = sqlx::query_as(
            "UPDATE identities
                SET admin_group = $3, email = coalesce($4, email), last_used_at = now()
              WHERE issuer = $1 AND subject = $2
             RETURNING old.admin_group IS NOT NULL, new.admin_group IS NOT NULL",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(admin_group.filter(is_in))
        .bind(self.email.map(EmailAddress::as_str))
        .fetch_one(&mut *conn)
        .await?;
        let entry = match (was_admin, is_admin) {
            (false, true) => InstanceAudit::SsoAdminGranted { user },
            (true, false) => InstanceAudit::SsoAdminRevoked { user },
            (true, true) | (false, false) => return Ok(()),
        };
        entry.record(conn, Actor::Account(user)).await
    }
}
