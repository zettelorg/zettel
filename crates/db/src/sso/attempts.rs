//! Sign-ins on their way to the provider and back.
//!
//! The browser holds the secret of an attempt. The row holds only the hash of the `state` derived from
//! it, so a stolen database helps nobody to finish somebody else's sign-in.

use std::fmt;
use std::time::SystemTime;

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{AppSignIn, InviteToken, ReturnPath, UserId};

use super::app::AppColumns;
use super::proof::{Connecting, Proof, is_recent};
use crate::cleanup::{SSO_ATTEMPTS, SSO_FOR_THE_APP, SSO_QUESTIONS};
use crate::codec::decode;
use crate::identity::locks::lock_own_account;
use crate::identity::sessions::lock_if_unchanged;
use crate::once::Unnamed;
use crate::write::retry;
use crate::{Db, DbError, Refusal, Secret, SecretHash, SessionPrincipal, VerifiedPassword};

/// The `state` that a browser brings back from the provider.
#[derive(Clone)]
pub struct AttemptState(String);

impl AttemptState {
    /// Check first that it belongs to the browser's attempt.
    #[must_use]
    pub fn new(state: &str) -> Self {
        Self(state.to_owned())
    }
}

impl Secret for AttemptState {
    fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for AttemptState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AttemptState(..)")
    }
}

/// What somebody leaves for the provider for.
#[derive(Debug, Clone, Copy)]
pub enum NewPurpose<'a> {
    SignIn(&'a ReturnPath),
    /// To prove who they are once more.
    Again(&'a ReturnPath),
    /// To accept an invite, with a new account if there is none.
    Invite(&'a SecretHash<InviteToken>),
    /// To connect the account they are signed in to.
    Link(&'a SessionPrincipal),
    /// To connect the account whose password they know, and sign in to it.
    PasswordLink(UserId, &'a VerifiedPassword),
    /// To say to the desktop app who they are, which waits for that on their computer.
    App(&'a AppSignIn),
}

/// An attempt that has come back. It cannot come back again.
#[derive(Debug, Clone)]
pub struct SsoAttempt {
    /// By this server's clock.
    pub began: SystemTime,
    pub purpose: SsoPurpose,
}

#[derive(Debug, Clone)]
pub enum SsoPurpose {
    SignIn(ReturnPath),
    Again(ReturnPath),
    Invite(SecretHash<InviteToken>),
    Link(Connecting),
    PasswordLink(Connecting),
    App(AppSignIn),
}

/// The columns that differ between purposes.
#[derive(Default)]
struct Columns<'a> {
    purpose: &'static str,
    return_to: Option<&'a str>,
    invite: Option<&'a SecretHash<InviteToken>>,
    connecting: Option<Connecting>,
    app: Option<&'a AppSignIn>,
}

#[derive(sqlx::FromRow)]
struct AttemptRow {
    purpose: String,
    return_to: Option<String>,
    invite_sha256: Option<Vec<u8>>,
    user_id: Option<Uuid>,
    session_id: Option<Uuid>,
    password_sha256: Option<Vec<u8>>,
    created_at: OffsetDateTime,
    #[sqlx(flatten)]
    app: AppColumns,
}

impl Db {
    /// Remembers an attempt for 10 minutes.
    ///
    /// # Errors
    ///
    /// For [`NewPurpose::Link`], `unauthenticated` if the session has ended meanwhile, and
    /// `reauthenticate` if the person has not proven recently who they are. For
    /// [`NewPurpose::PasswordLink`], `invalid_credentials` if the password has changed since it was
    /// checked, and `conflict` if the account is connected to `issuer` already. Otherwise fails if a
    /// query fails.
    pub async fn begin_sso(
        &self,
        state: &SecretHash<AttemptState>,
        issuer: &str,
        purpose: NewPurpose<'_>,
    ) -> Result<(), DbError> {
        retry(|| self.begin_sso_once(state, issuer, purpose)).await
    }

    async fn begin_sso_once(
        &self,
        state: &SecretHash<AttemptState>,
        issuer: &str,
        purpose: NewPurpose<'_>,
    ) -> Result<(), DbError> {
        let mut tx = self.write(Unnamed::SigningIn).await?;
        let columns = columns(tx.conn(), issuer, purpose).await?;
        let connecting = columns.connecting;
        let proof = connecting.as_ref().map(|it| &it.with);
        sqlx::query(
            "INSERT INTO sso_attempts (state_sha256, issuer, purpose, return_to, user_id,
                                       session_id, password_sha256, invite_sha256, app_purpose,
                                       app_challenge, app_state, app_port, expires_at)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, now() + interval '10 minutes')",
        )
        .bind(state.as_bytes())
        .bind(issuer)
        .bind(columns.purpose)
        .bind(columns.return_to)
        .bind(connecting.map(|it| it.user.0))
        .bind(proof.and_then(Proof::session))
        .bind(proof.and_then(Proof::password))
        .bind(columns.invite.map(SecretHash::as_bytes))
        .bind(columns.app.map(|app| app.purpose.as_str()))
        .bind(columns.app.map(|app| app.challenge.as_bytes().as_slice()))
        .bind(columns.app.map(|app| app.state.as_bytes().as_slice()))
        .bind(columns.app.map(|app| i32::from(app.port.get())))
        .execute(tx.conn())
        .await?;
        delete_expired(tx.conn()).await?;
        tx.commit().await
    }

    /// Takes the attempt that `state` belongs to. `None` if it is unknown, expired, taken already, or
    /// went to another provider.
    ///
    /// Call it before asking the provider anything, so that a callback that is sent twice does nothing
    /// the second time.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn take_sso_attempt(
        &self,
        state: &SecretHash<AttemptState>,
        issuer: &str,
    ) -> Result<Option<SsoAttempt>, DbError> {
        let row: Option<AttemptRow> = sqlx::query_as(
            "DELETE FROM sso_attempts
              WHERE state_sha256 = $1 AND issuer = $2 AND expires_at > now()
             RETURNING purpose, return_to, invite_sha256, user_id, session_id, password_sha256, created_at,
                       app_purpose, app_challenge, app_state, app_port",
        )
        .bind(state.as_bytes())
        .bind(issuer)
        .fetch_optional(&self.pool)
        .await?;
        row.map(SsoAttempt::try_from).transpose()
    }
}

/// Locks and checks what the purpose rests on.
async fn columns<'a>(
    conn: &mut PgConnection,
    issuer: &str,
    purpose: NewPurpose<'a>,
) -> Result<Columns<'a>, DbError> {
    Ok(match purpose {
        NewPurpose::SignIn(path) => Columns {
            purpose: "sign_in",
            return_to: Some(path.as_str()),
            ..Columns::default()
        },
        NewPurpose::Again(path) => Columns {
            purpose: "again",
            return_to: Some(path.as_str()),
            ..Columns::default()
        },
        NewPurpose::Invite(token) => Columns {
            purpose: "invite",
            invite: Some(token),
            ..Columns::default()
        },
        NewPurpose::Link(principal) => Columns {
            purpose: "link",
            connecting: Some(by_session(conn, principal).await?),
            ..Columns::default()
        },
        NewPurpose::PasswordLink(user, password) => Columns {
            purpose: "password_link",
            connecting: Some(by_password(conn, issuer, user, password).await?),
            ..Columns::default()
        },
        NewPurpose::App(app) => Columns {
            purpose: "app",
            app: Some(app),
            ..Columns::default()
        },
    })
}

pub(super) async fn by_session(
    conn: &mut PgConnection,
    principal: &SessionPrincipal,
) -> Result<Connecting, DbError> {
    lock_own_account(conn, principal).await?;
    if !is_recent(conn, principal).await? {
        return Err(Refusal::REAUTHENTICATE.into());
    }
    Ok(Connecting {
        user: principal.user_id(),
        with: Proof::Session(principal.session_id()),
    })
}

async fn by_password(
    conn: &mut PgConnection,
    issuer: &str,
    user: UserId,
    password: &VerifiedPassword,
) -> Result<Connecting, DbError> {
    let fingerprint = password.hash().fingerprint();
    if !lock_if_unchanged(conn, user, &fingerprint).await? {
        return Err(Refusal::WRONG_CREDENTIALS.into());
    }
    let is_connected: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM identities WHERE user_id = $1 AND issuer = $2)",
    )
    .bind(user.0)
    .bind(issuer)
    .fetch_one(conn)
    .await?;
    if is_connected {
        return Err(Refusal::CONNECTED_ALREADY.into());
    }
    Ok(Connecting {
        user,
        with: Proof::Password(fingerprint),
    })
}

/// Whoever begins an attempt clears away some that nobody finished, and never waits for somebody who
/// does the same.
async fn delete_expired(conn: &mut PgConnection) -> Result<(), DbError> {
    SSO_ATTEMPTS.delete(&mut *conn, 100).await?;
    SSO_QUESTIONS.delete(&mut *conn, 100).await?;
    SSO_FOR_THE_APP.delete(conn, 100).await?;
    Ok(())
}

impl TryFrom<AttemptRow> for SsoAttempt {
    type Error = DbError;

    /// The schema holds each purpose to its columns, so whatever is missing here is a bug.
    fn try_from(row: AttemptRow) -> Result<Self, DbError> {
        let missing = |what| DbError::Internal(anyhow::anyhow!("a stored attempt has no {what}"));
        let path = |path: Option<String>| decode(path.ok_or_else(|| missing("path"))?);
        let began = row.created_at.into();
        let connecting = |user: Option<Uuid>, session, password| {
            Ok::<_, DbError>(Connecting {
                user: UserId(user.ok_or_else(|| missing("account"))?),
                with: Proof::read(session, password)?,
            })
        };
        let purpose = match row.purpose.as_str() {
            "sign_in" => SsoPurpose::SignIn(path(row.return_to)?),
            "again" => SsoPurpose::Again(path(row.return_to)?),
            "invite" => {
                let invite = row.invite_sha256.as_deref().and_then(SecretHash::stored);
                SsoPurpose::Invite(invite.ok_or_else(|| missing("invite"))?)
            }
            "link" => SsoPurpose::Link(connecting(
                row.user_id,
                row.session_id,
                row.password_sha256,
            )?),
            "password_link" => SsoPurpose::PasswordLink(connecting(
                row.user_id,
                row.session_id,
                row.password_sha256,
            )?),
            "app" => SsoPurpose::App(row.app.read()?.ok_or_else(|| missing("app"))?),
            _ => return Err(missing("known purpose")),
        };
        Ok(Self { began, purpose })
    }
}
