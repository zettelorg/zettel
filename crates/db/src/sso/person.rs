//! Somebody at the provider, and the account they are connected to.

use std::fmt;
use std::time::SystemTime;

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{DisplayName, EmailAddress, UserId};

use super::KnownGroups;
use super::asking::{SealedRefreshToken, can_be_back, let_in_again};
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
    /// For a new account: something to call them, if only the beginning of their address.
    pub display_name: Option<&'a DisplayName>,
    /// What the provider calls them. An account that has its name from there gets this one.
    pub name: Option<&'a DisplayName>,
    /// Empty also when the provider says nothing about groups, or nothing that can be read: a claim
    /// that is missing never counts in somebody's favour.
    pub groups: &'a [String],
    /// When they logged in there, if the provider says so. That may be long before they came here.
    pub logged_in_at: Option<SystemTime>,
    /// When the provider said all this, if somebody had to be asked something before it counts. Whatever is known since
    /// then is newer, and stays.
    pub said_at: Option<SystemTime>,
    /// For asking the provider about them again, if it gave something for that.
    pub refresh: Option<&'a SealedRefreshToken>,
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
    /// The same. The provider had let them go, and lets them in again.
    Back(UserId),
    Disabled,
    Unknown,
}

impl<'a> ProviderPerson<'a> {
    /// Somebody of whom nothing else matters.
    pub(super) fn known_as(issuer: &'a str, subject: &'a str) -> Self {
        Self {
            issuer,
            subject,
            sid: None,
            email: None,
            display_name: None,
            name: None,
            groups: &[],
            logged_in_at: None,
            said_at: None,
            refresh: None,
        }
    }
}

impl ProviderPerson<'_> {
    /// Whether `user` is connected to somebody at this provider.
    pub(super) async fn has_account(
        &self,
        conn: &mut PgConnection,
        user: UserId,
    ) -> Result<bool, DbError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM identities WHERE issuer = $1 AND user_id = $2)",
        )
        .bind(self.issuer)
        .bind(user.0)
        .fetch_one(conn)
        .await?)
    }

    /// The account that is connected to them.
    pub(super) async fn connected(
        &self,
        conn: &mut PgConnection,
    ) -> Result<Option<UserId>, DbError> {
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
    ///
    /// The provider has let the person in. So an account that is disabled because it had let them go is enabled again
    /// here, if the caller commits.
    pub(super) async fn find(&self, conn: &mut PgConnection) -> Result<Known, DbError> {
        let known = self.look(&mut *conn).await?;
        if let Known::Back(user) = known {
            let_in_again(conn, user, self.issuer).await?;
            return Ok(Known::As(user));
        }
        Ok(known)
    }

    /// The same, and changes nothing.
    pub(super) async fn look(&self, conn: &mut PgConnection) -> Result<Known, DbError> {
        let Some(user) = self.connected(conn).await? else {
            // Whoever has an account and is gone is suspended, or an admin decides about them. A new way in there is none.
            return Ok(if self.is_listed_as_gone(conn).await? {
                Known::Disabled
            } else {
                Known::Unknown
            });
        };
        let is_enabled = lock_enabled(conn, user).await?;
        if self.connected(conn).await? != Some(user) {
            return Ok(Known::Unknown);
        }
        Ok(if is_enabled {
            Known::As(user)
        } else if can_be_back(conn, user, self.issuer, self.said_at).await? {
            Known::Back(user)
        } else {
            Known::Disabled
        })
    }

    /// Whether the provider has said something about them since it said this.
    async fn is_overtaken(&self, conn: &mut PgConnection) -> Result<bool, DbError> {
        let Some(said_at) = self.said_at else {
            return Ok(false);
        };
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sso_refresh_tokens
                             WHERE issuer = $1 AND subject = $2 AND greatest(signed_in_at, accepted_at) > $3)",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(OffsetDateTime::from(said_at))
        .fetch_one(conn)
        .await?)
    }

    /// Connects the person to `user`, whose row is locked or new and has the name `account_name` if it is from the
    /// provider. `false` if one of the two is connected already, or the provider's list has the person as gone: the only
    /// other way to a connection is [`super::given_up::take_over`], for somebody whom the list has an account for.
    pub(super) async fn connect(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        account_name: Option<&DisplayName>,
    ) -> Result<bool, DbError> {
        if self.is_listed_as_gone(&mut *conn).await? {
            return Ok(false);
        }
        let added = sqlx::query(
            "INSERT INTO identities (issuer, subject, user_id, email, name)
             VALUES ($1, $2, $3, $4, $5) ON CONFLICT DO NOTHING",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(user.0)
        .bind(self.email.map(EmailAddress::as_str))
        .bind(account_name.map(DisplayName::as_str))
        .execute(&mut *conn)
        .await?;
        if added.rows_affected() == 0 {
            return Ok(false);
        }
        sqlx::query("DELETE FROM sso_disconnected WHERE issuer = $1 AND subject = $2")
            .bind(self.issuer)
            .bind(self.subject)
            .execute(conn)
            .await?;
        Ok(true)
    }

    /// Whether nobody has ever said which groups they are in.
    pub(super) async fn has_no_known_groups(
        &self,
        conn: &mut PgConnection,
    ) -> Result<bool, DbError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM identities
                             WHERE issuer = $1 AND subject = $2 AND provider_groups IS NULL)",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .fetch_one(conn)
        .await?)
    }

    /// Whether an account that was connected to them has been disconnected, and none was connected since.
    pub(super) async fn has_disconnected(&self, conn: &mut PgConnection) -> Result<bool, DbError> {
        Ok(sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM sso_disconnected WHERE issuer = $1 AND subject = $2)",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .fetch_one(conn)
        .await?)
    }

    /// Gives `user`, whose row is locked, the name that the provider says now, unless they have one that is not
    /// from there.
    async fn rename(&self, conn: &mut PgConnection, user: UserId) -> Result<(), DbError> {
        let Some(name) = self.name else {
            return Ok(());
        };
        // Whoever has another name than the provider gave them has chosen it here.
        let is_from_there: Option<i32> = sqlx::query_scalar(
            "UPDATE identities i SET name = $4 FROM users u
              WHERE i.issuer = $1 AND i.subject = $2 AND u.id = $3
                AND u.display_name = coalesce(i.name, $4)
             RETURNING 1",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(user.0)
        .bind(name.as_str())
        .fetch_optional(&mut *conn)
        .await?;
        if is_from_there.is_some() {
            sqlx::query("UPDATE users SET display_name = $2 WHERE id = $1 AND display_name <> $2")
                .bind(user.0)
                .bind(name.as_str())
                .execute(conn)
                .await?;
        }
        Ok(())
    }

    /// Writes down their name and address, as the provider says them without anybody signing in. `user` is connected and
    /// locked.
    pub(super) async fn describe(
        &self,
        conn: &mut PgConnection,
        user: UserId,
    ) -> Result<(), DbError> {
        self.rename(&mut *conn, user).await?;
        sqlx::query(
            "UPDATE identities SET email = coalesce($3, email) WHERE issuer = $1 AND subject = $2",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(self.email.map(EmailAddress::as_str))
        .execute(conn)
        .await?;
        Ok(())
    }

    /// Whether the list that the provider keeps here has them, and says that they are not active. It stays so until the
    /// caller is done: whoever changes the list waits, and then finds what the caller has connected.
    pub(super) async fn is_listed_as_gone(&self, conn: &mut PgConnection) -> Result<bool, DbError> {
        let is_gone: Option<bool> = sqlx::query_scalar(
            "SELECT NOT is_active AND NOT is_overruled FROM scim_people WHERE issuer = $1 AND subject = $2 FOR SHARE",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .fetch_optional(conn)
        .await?;
        Ok(is_gone == Some(true))
    }

    /// Writes down what the provider says at a sign-in, and logs a change of what its group gives.
    pub(super) async fn update(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        admin_group: Option<&str>,
    ) -> Result<(), DbError> {
        sqlx::query(
            "UPDATE identities SET last_used_at = now() WHERE issuer = $1 AND subject = $2",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .execute(&mut *conn)
        .await?;
        if self.is_overtaken(&mut *conn).await? {
            return Ok(());
        }
        self.follow(conn, user, (admin_group, true), Actor::Account(user))
            .await
    }

    /// The same for what it says when it is asked about them again, which is no sign-in. If it `is_known` which groups
    /// they are in, not being in the one of the admins ends that role. `by` is whose doing it is: nobody has to be there
    /// when the server asks.
    pub(super) async fn follow(
        &self,
        conn: &mut PgConnection,
        user: UserId,
        (admin_group, is_known): (Option<&str>, bool),
        by: Actor,
    ) -> Result<(), DbError> {
        self.rename(&mut *conn, user).await?;
        let is_in = |group: &&str| self.groups.iter().any(|name| name == group);
        let (was_admin, is_admin): (bool, bool) = sqlx::query_as(
            "UPDATE identities
                SET admin_group = CASE WHEN $5 THEN $3 ELSE admin_group END, email = coalesce($4, email),
                    provider_groups = CASE WHEN n.is_newest THEN $6 ELSE provider_groups END,
                    old_groups = CASE WHEN n.is_newest THEN '{}' ELSE old_groups END,
                    groups_named_at = CASE WHEN n.is_newest THEN coalesce($7, clock_timestamp()) ELSE groups_named_at END
               FROM (SELECT $6::text[] IS NOT NULL AND NOT coalesce(groups_said_at > $7, FALSE) AS is_newest
                       FROM identities WHERE issuer = $1 AND subject = $2) n
              WHERE issuer = $1 AND subject = $2
             RETURNING old.admin_group IS NOT NULL, new.admin_group IS NOT NULL",
        )
        .bind(self.issuer)
        .bind(self.subject)
        .bind(admin_group.filter(is_in))
        .bind(self.email.map(EmailAddress::as_str))
        .bind(is_known)
        .bind(KnownGroups::new(self.groups).map(|_| self.groups))
        .bind(self.said_at.map(OffsetDateTime::from))
        .fetch_one(&mut *conn)
        .await?;
        let entry = match (was_admin, is_admin) {
            (false, true) => InstanceAudit::SsoAdminGranted { user },
            (true, false) => InstanceAudit::SsoAdminRevoked { user },
            (true, true) | (false, false) => return Ok(()),
        };
        entry.record(conn, by).await
    }
}
