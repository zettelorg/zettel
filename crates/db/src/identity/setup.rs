//! Whether somebody has claimed this server.

use sqlx::PgConnection;
use zettel_api::{
    ApiErrorCode, InstanceRole, Me, SetupToken, WorkspaceName, WorkspaceRole, WorkspaceSlug,
};

use super::sessions::insert_session;
use super::{NewAccount, NewSession, insert_account};
use crate::once::By;
use crate::write::retry;
use crate::{Actor, Db, DbError, InstanceAudit, NamedChange, Refusal, SecretHash};

const CLAIMED: Refusal = Refusal::new(ApiErrorCode::Conflict, "this server is set up already");

/// A server belongs to nobody until its first admin claims it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetupState {
    Unclaimed,
    Claimed,
}

#[derive(sqlx::FromRow)]
struct Settings {
    is_claimed: bool,
    setup_token_sha256: Option<Vec<u8>>,
}

/// Reads [`Settings`].
macro_rules! settings {
    ($lock:literal) => {
        concat!(
            "SELECT claimed_at IS NOT NULL AS is_claimed, setup_token_sha256 FROM instance_settings",
            $lock
        )
    };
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

    /// Whether `token` claims this server now. Ask before a password is hashed, so that a made-up
    /// link costs nothing. [`Db::claim_instance`] looks again.
    ///
    /// # Errors
    ///
    /// `conflict` if the server is claimed, and [`Refusal::LINK_INVALID`] if the token is not the
    /// latest one. Otherwise fails if the query fails.
    pub async fn check_setup_link(&self, token: &SecretHash<SetupToken>) -> Result<(), DbError> {
        let settings = sqlx::query_as(settings!("")).fetch_one(&self.pool).await?;
        may_claim(&settings, token).map_err(DbError::from)
    }

    /// Makes the first account, an admin, with a workspace of its own, and signs it in.
    ///
    /// # Errors
    ///
    /// As [`Db::check_setup_link`].
    pub async fn claim_instance(
        &self,
        token: &SecretHash<SetupToken>,
        account: NewAccount<'_>,
        workspace: &WorkspaceName,
        session: NewSession<'_>,
        change: Option<NamedChange>,
    ) -> Result<Me, DbError> {
        retry(|| self.claim_instance_once(token, account, workspace, session, change)).await
    }

    async fn claim_instance_once(
        &self,
        token: &SecretHash<SetupToken>,
        account: NewAccount<'_>,
        workspace: &WorkspaceName,
        session: NewSession<'_>,
        change: Option<NamedChange>,
    ) -> Result<Me, DbError> {
        let mut tx = self.write(By::Holder(change)).await?;
        claim(tx.conn(), token).await?;
        let user = insert_account(tx.conn(), account, InstanceRole::Admin).await?;
        tx.is_by(user).await?;
        InstanceAudit::InstanceClaimed { by: user }
            .record(tx.conn(), Actor::Account(user))
            .await?;
        let slug = WorkspaceSlug::from_name(workspace.as_str());
        let creator = (user, InstanceRole::Admin);
        let tx = tx.new_workspace(workspace, &slug, creator).await?;
        let mut tx = tx.join(user, WorkspaceRole::Owner).await?;
        insert_session(tx.conn(), user, session).await?;
        let me = self.account_on(tx.conn(), user, None).await?;
        tx.commit().await?;
        Ok(me)
    }
}

/// Uses the token up. Of two people with the same link, the second one waits here and then sees that
/// somebody was first.
async fn claim(conn: &mut PgConnection, token: &SecretHash<SetupToken>) -> Result<(), DbError> {
    let settings = sqlx::query_as(settings!(" FOR UPDATE"))
        .fetch_one(&mut *conn)
        .await?;
    may_claim(&settings, token)?;
    sqlx::query("UPDATE instance_settings SET claimed_at = now(), setup_token_sha256 = NULL")
        .execute(conn)
        .await?;
    Ok(())
}

fn may_claim(settings: &Settings, token: &SecretHash<SetupToken>) -> Result<(), Refusal> {
    if settings.is_claimed {
        return Err(CLAIMED);
    }
    match &settings.setup_token_sha256 {
        Some(stored) if token.matches(stored) => Ok(()),
        Some(_) | None => Err(Refusal::LINK_INVALID),
    }
}
