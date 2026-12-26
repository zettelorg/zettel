//! Whether somebody has claimed this server.

use zettel_api::SetupToken;

use crate::{Db, DbError, SecretHash};

/// A server belongs to nobody until its first admin claims it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupState {
    Unclaimed,
    Claimed,
}

impl Db {
    /// Whether the server still waits for its first admin.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn setup_state(&self) -> Result<SetupState, DbError> {
        let claimed: bool =
            sqlx::query_scalar("SELECT claimed_at IS NOT NULL FROM instance_settings")
                .fetch_one(&self.pool)
                .await?;
        Ok(if claimed {
            SetupState::Claimed
        } else {
            SetupState::Unclaimed
        })
    }

    /// Makes `token` the one that claims this server, instead of the one before. Does nothing once
    /// it is claimed, and says so: a link is worth showing only while the answer is `Unclaimed`.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn replace_setup_token(
        &self,
        token: &SecretHash<SetupToken>,
    ) -> Result<SetupState, DbError> {
        let done = sqlx::query(
            "UPDATE instance_settings SET setup_token_sha256 = $1 WHERE claimed_at IS NULL",
        )
        .bind(token.as_bytes())
        .execute(&self.pool)
        .await?;
        Ok(match done.rows_affected() {
            0 => SetupState::Claimed,
            _ => SetupState::Unclaimed,
        })
    }
}
