//! Whether somebody has claimed this server.

use crate::{Db, DbError};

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
}
