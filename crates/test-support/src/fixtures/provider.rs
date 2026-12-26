//! Accounts that are connected to a sign-in provider.

use sqlx::PgPool;

use super::Actor;

/// A provider's name for itself.
pub const ISSUER: &str = "https://auth.example.org/application/o/zettel/";

impl Actor {
    /// Connects the account to a person at `issuer`. With `admin_group`, that group makes them an
    /// admin of the server.
    ///
    /// # Errors
    ///
    /// Fails if the account is connected there already.
    pub async fn connect(
        &self,
        pool: &PgPool,
        issuer: &str,
        admin_group: Option<&str>,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO identities (issuer, subject, user_id, admin_group)
             VALUES ($1, $2, $3, $4)",
        )
        .bind(issuer)
        .bind(self.subject())
        .bind(self.id.0)
        .bind(admin_group)
        .execute(pool)
        .await?;
        Ok(())
    }

    /// Makes the actor's session one that began at `issuer`, where the account is connected.
    ///
    /// # Errors
    ///
    /// Fails if the account is not connected there.
    pub async fn began_at(&self, pool: &PgPool, issuer: &str) -> anyhow::Result<()> {
        sqlx::query("INSERT INTO sso_sessions (session_id, issuer, subject) VALUES ($1, $2, $3)")
            .bind(self.session.0)
            .bind(issuer)
            .bind(self.subject())
            .execute(pool)
            .await?;
        Ok(())
    }

    /// Leaves the account in the middle of being connected, twice: once with the browser at `issuer`,
    /// and once at the last question. Both
    /// rest on the password, so they do not end by themselves when a session does.
    ///
    /// # Errors
    ///
    /// Fails if the account has such an attempt already.
    pub async fn is_connecting(&self, pool: &PgPool, issuer: &str) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO sso_attempts (state_sha256, issuer, purpose, user_id, password_sha256,
                                       expires_at)
             VALUES (sha256($1::uuid::text::bytea), $2, 'password_link', $1, sha256('password'),
                     now() + interval '10 minutes')",
        )
        .bind(self.id.0)
        .bind(issuer)
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO sso_pending_links (id, secret_sha256, user_id, password_sha256, issuer, subject,
                                            auth_time, expires_at)
             VALUES (gen_random_uuid(), sha256($1::uuid::text::bytea), $1, sha256('password'), $2, $3, now(),
                     now() + interval '10 minutes')",
        )
        .bind(self.id.0)
        .bind(issuer)
        .bind(self.subject())
        .execute(pool)
        .await?;
        Ok(())
    }

    /// The provider's name for the person.
    #[must_use]
    pub fn subject(&self) -> String {
        format!("subject-of-{}", self.email)
    }
}
