//! Connecting an account that exists to somebody at the provider. Nothing is connected before the
//! person has seen both and said yes.

use std::fmt;
use std::time::SystemTime;

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{ConnectionId, ConnectionKind, EmailAddress, SsoFailure, UserId, is_hex_secret};

use super::asking::{SealedRefreshToken, keep_token};
use super::given_up::{Holder, lock_both, take_over};
use super::person::ProviderPerson;
use super::proof::{Connecting, Proof};
use super::scim::{hold_list, join_all};
use super::sign_in::{SsoOutcome, SsoRules, SsoSession, begin_session};
use crate::codec::decode;
use crate::identity::sessions::end_replaced;
use crate::once::{By, Unnamed};
use crate::write::{WriteTx, retry};
use crate::{Actor, Db, DbError, InstanceAudit, Refusal, Secret, SecretHash, SessionPrincipal};

/// What a browser holds while it is asked whether to connect, or whether to let the desktop app in. Like a session's secret, it travels only
/// in a cookie.
#[derive(Clone)]
pub struct PendingSecret(String);

impl PendingSecret {
    #[must_use]
    pub fn from_bytes(random: &[u8; 32]) -> Self {
        Self(hex::encode(random))
    }

    /// Reads what a browser sent. `None` if it cannot be a secret.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        is_hex_secret(text).then(|| Self(text.to_owned()))
    }

    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl Secret for PendingSecret {
    fn text(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for PendingSecret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PendingSecret(..)")
    }
}

/// What the person is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldConnection {
    pub id: ConnectionId,
    pub kind: ConnectionKind,
    pub account_email: EmailAddress,
    pub provider_email: Option<String>,
    /// An account that the provider's list made for the same person, and that nobody has used, ends with a yes.
    pub replaces_unused: bool,
}

/// Who says yes.
#[derive(Debug, Clone, Copy)]
pub enum ConfirmedBy<'a> {
    /// The session that asked, for [`ConnectionKind::Link`].
    Session(&'a SessionPrincipal),
    /// Whoever typed the password before, for [`ConnectionKind::SignIn`]. They get this session.
    Password {
        rules: &'a SsoRules,
        session: SsoSession<'a>,
    },
}

impl From<ConfirmedBy<'_>> for By {
    fn from(by: ConfirmedBy<'_>) -> Self {
        match by {
            ConfirmedBy::Session(principal) => principal.into(),
            ConfirmedBy::Password { .. } => Unnamed::SigningIn.into(),
        }
    }
}

#[derive(sqlx::FromRow)]
struct HeldRow {
    user_id: Uuid,
    session_id: Option<Uuid>,
    password_sha256: Option<Vec<u8>>,
    subject: String,
    sid: Option<String>,
    email: Option<String>,
    auth_time: OffsetDateTime,
}

impl Db {
    /// Keeps the answer of the provider for 10 minutes, until the person says yes with `secret`.
    /// `logged_in_at` proves that they logged in there for this attempt.
    ///
    /// Whatever took the account back while the person was at the provider also ends this: a reset
    /// found no attempt to delete then, because the callback had taken it.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn hold_connection(
        &self,
        secret: &SecretHash<PendingSecret>,
        connecting: &Connecting,
        person: &ProviderPerson<'_>,
        logged_in_at: SystemTime,
    ) -> Result<SsoOutcome, DbError> {
        retry(|| self.hold_connection_once(secret, connecting, person, logged_in_at)).await
    }

    async fn hold_connection_once(
        &self,
        secret: &SecretHash<PendingSecret>,
        connecting: &Connecting,
        person: &ProviderPerson<'_>,
        logged_in_at: SystemTime,
    ) -> Result<SsoOutcome, DbError> {
        let mut tx = self.write(Unnamed::SigningIn).await?;
        let outcome = hold_on(tx.conn(), secret, connecting, person, logged_in_at).await?;
        tx.commit().await?;
        Ok(outcome)
    }

    /// The question that waits for `secret`.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn pending_connection(
        &self,
        secret: &SecretHash<PendingSecret>,
        issuer: &str,
    ) -> Result<Option<HeldConnection>, DbError> {
        let row: Option<(Uuid, bool, String, Option<String>, bool)> = sqlx::query_as(
            "SELECT p.id, p.session_id IS NOT NULL, u.email, p.email,
                    EXISTS (SELECT 1 FROM identities i WHERE i.issuer = p.issuer AND i.subject = p.subject)
               FROM sso_pending_links p JOIN users u ON u.id = p.user_id
              WHERE p.secret_sha256 = $1 AND p.issuer = $2 AND p.expires_at > now()
                AND u.disabled_at IS NULL",
        )
        .bind(secret.as_bytes())
        .bind(issuer)
        .fetch_optional(&self.pool)
        .await?;
        row.map(
            |(id, has_session, account_email, provider_email, replaces_unused)| {
                Ok(HeldConnection {
                    id: ConnectionId(id),
                    kind: if has_session {
                        ConnectionKind::Link
                    } else {
                        ConnectionKind::SignIn
                    },
                    account_email: decode(account_email)?,
                    provider_email,
                    replaces_unused,
                })
            },
        )
        .transpose()
    }

    /// Connects the account, after the person was shown `question` and said yes to it.
    ///
    /// A browser holds the secret of its newest question only. If an older tab says yes, `secret` belongs to
    /// another question, maybe about another account, and nothing happens.
    ///
    /// # Errors
    ///
    /// `not_found` if nothing waits for `secret`, it is another question, it took too long, or the password
    /// has changed since it was typed. `unauthenticated` if the session that asked has ended, or `by` is not
    /// who asked. `conflict` if one of the two is connected already. Nothing is used up then. Otherwise
    /// fails if a query fails.
    pub async fn confirm_connection(
        &self,
        secret: &SecretHash<PendingSecret>,
        issuer: &str,
        question: ConnectionId,
        by: ConfirmedBy<'_>,
    ) -> Result<(), DbError> {
        retry(|| self.confirm_connection_once(secret, issuer, question, by)).await
    }

    async fn confirm_connection_once(
        &self,
        secret: &SecretHash<PendingSecret>,
        issuer: &str,
        question: ConnectionId,
        by: ConfirmedBy<'_>,
    ) -> Result<(), DbError> {
        let mut tx = self.write(by).await?;
        // What the provider says at this moment about their groups comes before this, or finds them connected.
        hold_list(tx.conn()).await?;
        let row = read_held(tx.conn(), secret, issuer, question).await?;
        let user = UserId(row.user_id);
        let proof = Proof::read(row.session_id, row.password_sha256)?;
        let connecting = Connecting { user, with: proof };
        let who = ProviderPerson::known_as(issuer, &row.subject);
        let holder = who.holder(tx.conn()).await?;
        lock_both(tx.conn(), user, holder).await?;
        require_asker(tx.conn(), &connecting, by).await?;
        if let ConfirmedBy::Password { session, .. } = by {
            end_replaced(&mut tx, session.replaces).await?;
        }
        let refresh = take_held(tx.conn(), secret).await?;
        let email = row.email.map(decode).transpose()?;
        let person = ProviderPerson {
            issuer,
            subject: &row.subject,
            sid: row.sid.as_deref(),
            email: email.as_ref(),
            display_name: None,
            name: None,
            groups: &[],
            logged_in_at: Some(row.auth_time.into()),
            // They had to log in there for this.
            said_at: Some(row.auth_time.into()),
            refresh: refresh.as_ref(),
        };
        match person.holder(tx.conn()).await? {
            Holder::Unused(unused) if !person.has_account(tx.conn(), user).await? => {
                take_over(&mut tx, &person, unused, user).await?;
            }
            Holder::Nobody if person.connect(tx.conn(), user, None).await? => {
                join_all(tx.conn(), issuer, &row.subject).await?;
            }
            Holder::Gone => return Err(Refusal::NOTHING_TO_CONFIRM.into()),
            Holder::Nobody | Holder::Unused(_) | Holder::Somebody => {
                return Err(Refusal::CONNECTED_ALREADY.into());
            }
        }
        InstanceAudit::SsoConnected { user }
            .record(tx.conn(), Actor::Account(user))
            .await?;
        start_session_of(&mut tx, &person, user, row.auth_time, by).await?;
        tx.commit().await
    }

    /// Forgets the question, after a no.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn drop_connection(&self, secret: &SecretHash<PendingSecret>) -> Result<(), DbError> {
        sqlx::query("DELETE FROM sso_pending_links WHERE secret_sha256 = $1")
            .bind(secret.as_bytes())
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

/// Keeps the question, in the transaction of whoever found out who it is. A refusal writes nothing.
pub(super) async fn hold_on(
    conn: &mut PgConnection,
    secret: &SecretHash<PendingSecret>,
    connecting: &Connecting,
    person: &ProviderPerson<'_>,
    logged_in_at: SystemTime,
) -> Result<SsoOutcome, DbError> {
    if !connecting.still_holds(conn).await? {
        return Ok(SsoOutcome::Refused(SsoFailure::Expired));
    }
    let holder = person.holder(conn).await?;
    if holder == Holder::Gone {
        return Ok(SsoOutcome::Refused(SsoFailure::AccountDisabled));
    }
    if holder == Holder::Somebody || person.has_account(conn, connecting.user).await? {
        return Ok(SsoOutcome::Refused(SsoFailure::AlreadyLinked));
    }
    sqlx::query(
        "INSERT INTO sso_pending_links (id, secret_sha256, user_id, session_id, password_sha256,
                                        issuer, subject, sid, email, auth_time, refresh_sealed, expires_at)
         VALUES ($10, $1, $2, $3, $4, $5, $6, $7, $8, $9, $11, now() + interval '10 minutes')",
    )
    .bind(secret.as_bytes())
    .bind(connecting.user.0)
    .bind(connecting.with.session())
    .bind(connecting.with.password())
    .bind(person.issuer)
    .bind(person.subject)
    .bind(person.sid)
    .bind(person.email.map(EmailAddress::as_str))
    .bind(OffsetDateTime::from(logged_in_at))
    .bind(ConnectionId::generate().0)
    .bind(person.refresh.map(SealedRefreshToken::as_bytes))
    .execute(conn)
    .await?;
    Ok(SsoOutcome::Done(connecting.user))
}

async fn read_held(
    conn: &mut PgConnection,
    secret: &SecretHash<PendingSecret>,
    issuer: &str,
    question: ConnectionId,
) -> Result<HeldRow, DbError> {
    let row: Option<HeldRow> = sqlx::query_as(
        "SELECT user_id, session_id, password_sha256, subject, sid, email, auth_time
           FROM sso_pending_links
          WHERE secret_sha256 = $1 AND issuer = $2 AND id = $3 AND expires_at > now()",
    )
    .bind(secret.as_bytes())
    .bind(issuer)
    .bind(question.0)
    .fetch_optional(conn)
    .await?;
    row.ok_or_else(|| Refusal::NOTHING_TO_CONFIRM.into())
}

/// Locks the account, and makes sure that whoever says yes is who asked.
async fn require_asker(
    conn: &mut PgConnection,
    connecting: &Connecting,
    by: ConfirmedBy<'_>,
) -> Result<(), DbError> {
    let (holds, refusal) = match (&connecting.with, by) {
        (Proof::Session(asked), ConfirmedBy::Session(principal)) => {
            let is_same = *asked == principal.session_id();
            let holds = is_same && connecting.still_holds(conn).await?;
            (holds, Refusal::SIGN_IN_FIRST)
        }
        (Proof::Password(_), ConfirmedBy::Password { .. }) => (
            connecting.still_holds(conn).await?,
            Refusal::NOTHING_TO_CONFIRM,
        ),
        (Proof::Session(_), ConfirmedBy::Password { .. })
        | (Proof::Password(_), ConfirmedBy::Session(_)) => (false, Refusal::SIGN_IN_FIRST),
    };
    if holds { Ok(()) } else { Err(refusal.into()) }
}

/// Whoever deletes the row connects the account. A second yes, or a reset that came first, finds
/// nothing. The token is the one that is there now: since it was read, the server may have sealed it with another key.
async fn take_held(
    conn: &mut PgConnection,
    secret: &SecretHash<PendingSecret>,
) -> Result<Option<SealedRefreshToken>, DbError> {
    let taken: Option<(Option<Vec<u8>>,)> = sqlx::query_as(
        "DELETE FROM sso_pending_links WHERE secret_sha256 = $1 RETURNING refresh_sealed",
    )
    .bind(secret.as_bytes())
    .fetch_optional(conn)
    .await?;
    let (sealed,) = taken.ok_or(Refusal::NOTHING_TO_CONFIRM)?;
    Ok(sealed.map(SealedRefreshToken::new))
}

async fn start_session_of(
    tx: &mut WriteTx,
    person: &ProviderPerson<'_>,
    user: UserId,
    auth_time: OffsetDateTime,
    by: ConfirmedBy<'_>,
) -> Result<(), DbError> {
    match by {
        // They go on with the session that they have.
        ConfirmedBy::Session(_) => keep_token(tx.conn(), user, person).await,
        ConfirmedBy::Password { rules, session } => {
            let session = SsoSession {
                logged_in_at: Some(auth_time.into()),
                ..session
            };
            begin_session(tx.conn(), person, user, rules, session).await
        }
    }
}
