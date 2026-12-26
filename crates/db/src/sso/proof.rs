//! Who asked for an account to be connected, checked again each time it matters.

use std::fmt;

use sqlx::PgConnection;
use uuid::Uuid;
use zettel_api::{SessionId, UserId};

use crate::identity::sessions::lock_if_unchanged;
use crate::{DbError, SessionPrincipal};

/// How old a session, or the login at the provider behind it, may be for a change to the ways into
/// the account. `$1` is the session.
///
/// A session that began at the provider without a new login there does not count: nobody proved
/// anything then but that the browser was left open.
const IS_RECENT: &str = "SELECT s.created_at > now() - interval '15 minutes'
            AND (o.session_id IS NULL OR coalesce(o.auth_time > now() - interval '15 minutes', false))
       FROM sessions s LEFT JOIN sso_sessions o ON o.session_id = s.id
      WHERE s.id = $1";

/// An account that somebody is connecting, and what they proved that it is theirs with. Comes only
/// from an attempt that was made with that proof.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Connecting {
    pub(super) user: UserId,
    pub(super) with: Proof,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Proof {
    Session(SessionId),
    /// The fingerprint of the password hash that was checked.
    Password([u8; 32]),
}

impl fmt::Debug for Connecting {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let with = match self.with {
            Proof::Session(_) => "a session",
            Proof::Password(_) => "a password",
        };
        write!(f, "Connecting({:?} with {with})", self.user)
    }
}

impl Proof {
    /// From the two columns, of which one is set.
    pub(super) fn read(session: Option<Uuid>, password: Option<Vec<u8>>) -> Result<Self, DbError> {
        let read = match (session, password) {
            (Some(id), None) => Some(Self::Session(SessionId(id))),
            (None, Some(fingerprint)) => fingerprint.try_into().ok().map(Self::Password),
            (Some(_), Some(_)) | (None, None) => None,
        };
        read.ok_or_else(|| DbError::Internal(anyhow::anyhow!("a proof is neither of the two")))
    }

    pub(super) fn session(&self) -> Option<Uuid> {
        match self {
            Self::Session(id) => Some(id.0),
            Self::Password(_) => None,
        }
    }

    pub(super) fn password(&self) -> Option<&[u8]> {
        match self {
            Self::Session(_) => None,
            Self::Password(fingerprint) => Some(fingerprint),
        }
    }
}

impl Connecting {
    /// Locks the account, and says whether the proof still holds: the account is enabled, and the
    /// session is there, or the password is still the one that was checked.
    pub(super) async fn still_holds(&self, conn: &mut PgConnection) -> Result<bool, DbError> {
        match &self.with {
            Proof::Session(id) => hold_session(conn, self.user, *id).await,
            Proof::Password(checked) => lock_if_unchanged(conn, self.user, checked).await,
        }
    }
}

/// The same for whoever sent this request.
pub(super) async fn hold_own_session(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
) -> Result<bool, DbError> {
    hold_session(conn, principal.user_id(), principal.session_id()).await
}

/// Locks the account and then the session. A `DELETE` of the session waits for the end of this
/// transaction; noting its last use does not.
async fn hold_session(
    conn: &mut PgConnection,
    user: UserId,
    session: SessionId,
) -> Result<bool, DbError> {
    if !lock_enabled(conn, user).await? {
        return Ok(false);
    }
    let found: Option<i32> = sqlx::query_scalar(
        "SELECT 1 FROM sessions WHERE id = $1 AND user_id = $2 AND expires_at > now()
            FOR KEY SHARE",
    )
    .bind(session.0)
    .bind(user.0)
    .fetch_optional(conn)
    .await?;
    Ok(found.is_some())
}

/// Locks the account. `false` if it is disabled or gone.
pub(super) async fn lock_enabled(conn: &mut PgConnection, user: UserId) -> Result<bool, DbError> {
    let enabled: Option<bool> =
        sqlx::query_scalar("SELECT disabled_at IS NULL FROM users WHERE id = $1 FOR NO KEY UPDATE")
            .bind(user.0)
            .fetch_optional(conn)
            .await?;
    Ok(enabled.unwrap_or(false))
}

/// Whether the person has proven a moment ago who they are. See [`IS_RECENT`].
pub(super) async fn is_recent(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
) -> Result<bool, DbError> {
    let recent: Option<bool> = sqlx::query_scalar(IS_RECENT)
        .bind(principal.session_id().0)
        .fetch_optional(conn)
        .await?;
    Ok(recent.unwrap_or(false))
}
