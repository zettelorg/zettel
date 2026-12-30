//! Signing in to the desktop app through the browser of the system.
//!
//! A row is made when the provider has said who it is, and lets nobody in: the browser is asked first, and a yes
//! makes a code of it. The app gives the code back with the secret that it began with, and only that makes a
//! session. Whoever takes a code uses it up, whatever comes of it.
//!
//! Whoever takes a row and an account locks the row first. A logout of the provider does so too
//! (`logout.rs`), so it finds either the row or the session that was made of it, also of somebody who had no
//! account to lock before.

use std::time::{Duration, SystemTime};

use sqlx::PgConnection;
use time::OffsetDateTime;
use uuid::Uuid;
use zettel_api::{
    AppPort, AppSignIn, AppSignInChallenge, AppSignInCode, AppSignInId, AppSignInPurpose,
    AppSignInState, AppSignInVerifier, DisplayName, EmailAddress, SsoFailure,
};

use super::asking::SealedRefreshToken;
use super::attempts::by_session;
use super::links::{PendingSecret, hold_on};
use super::person::{Known, ProviderPerson};
use super::sign_in::{
    Admit, SsoOutcome, SsoRules, SsoSession, account_of, begin_session, why_unknown,
};
use crate::codec::decode;
use crate::identity::sessions::end_replaced;
use crate::once::{By, Unnamed};
use crate::write::{WriteTx, retry};
use crate::{Db, DbError, Refusal, SecretHash, SessionPrincipal, SetupState};

/// How long the whole way through the browser may take, from its first step to the answer. The app waits a minute
/// longer, which is how long the code lasts after a yes (`PATIENCE_MS` in `desktop/src/main/sign-in/trips.ts`).
const ALL_OF_IT: Duration = Duration::from_secs(10 * 60);

/// An attempt that has come back from the provider, for the app.
#[derive(Debug, Clone, Copy)]
pub struct AppAttempt {
    pub app: AppSignIn,
    /// When it began, by this server's clock.
    pub began: SystemTime,
    /// When the person logged in at the provider, if that was asked for and proven.
    pub logged_in_at: Option<SystemTime>,
}

/// What the browser is asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldAppSignIn {
    pub id: AppSignInId,
    pub purpose: AppSignInPurpose,
    pub who: Option<String>,
}

/// Where the app waits, and what it knows the answer by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppWaits {
    pub port: AppPort,
    pub state: AppSignInState,
}

/// What the app brings.
#[derive(Debug, Clone, Copy)]
pub struct AppClaim<'a> {
    pub issuer: &'a str,
    /// What the app began this for.
    pub purpose: AppSignInPurpose,
    pub code: &'a SecretHash<AppSignInCode>,
    pub verifier: &'a SecretHash<AppSignInVerifier>,
}

/// What the app is to get for it.
#[derive(Debug, Clone, Copy)]
pub enum AppGets<'a> {
    /// A session, for everything but [`AppSignInPurpose::Link`].
    Session {
        rules: &'a SsoRules,
        admit: Admit,
        session: SsoSession<'a>,
    },
    /// The question whether to connect the account of this session, which is the one in the app.
    Question {
        principal: &'a SessionPrincipal,
        secret: &'a SecretHash<PendingSecret>,
    },
}

impl AppGets<'_> {
    fn fits(&self, purpose: AppSignInPurpose) -> bool {
        match self {
            Self::Session { .. } => purpose != AppSignInPurpose::Link,
            Self::Question { .. } => purpose == AppSignInPurpose::Link,
        }
    }
}

impl From<AppGets<'_>> for By {
    fn from(gets: AppGets<'_>) -> Self {
        match gets {
            AppGets::Session { .. } => Unnamed::SigningIn.into(),
            AppGets::Question { principal, .. } => principal.into(),
        }
    }
}

/// Who it is, as the provider said when the browser came back.
#[derive(Clone)]
pub struct AppPerson {
    pub subject: String,
    pub sid: Option<String>,
    pub email: Option<EmailAddress>,
    pub display_name: Option<DisplayName>,
    pub name: Option<DisplayName>,
    /// Empty also if it said nothing about them.
    pub groups: Vec<String>,
    /// When they logged in there, if it said so.
    pub logged_in_at: Option<SystemTime>,
    /// When it said all this.
    pub said_at: SystemTime,
    pub refresh: Option<SealedRefreshToken>,
}

impl AppPerson {
    #[must_use]
    pub fn at<'a>(&'a self, issuer: &'a str) -> ProviderPerson<'a> {
        ProviderPerson {
            issuer,
            subject: &self.subject,
            sid: self.sid.as_deref(),
            email: self.email.as_ref(),
            display_name: self.display_name.as_ref(),
            name: self.name.as_ref(),
            groups: &self.groups,
            logged_in_at: self.logged_in_at,
            said_at: Some(self.said_at),
            refresh: self.refresh.as_ref(),
        }
    }
}

/// Without the claims, so that it can be logged.
impl std::fmt::Debug for AppPerson {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AppPerson(..)")
    }
}

/// What a code was worth.
#[derive(Debug)]
pub enum AppClaimed {
    /// Nothing: it is unknown, used or too old, or the app that brings it is not the one that began.
    Nothing,
    By(Box<AppPerson>, SsoOutcome),
}

#[derive(sqlx::FromRow)]
struct AnswerRow {
    in_time: bool,
    issuer: String,
    purpose: String,
    challenge: Vec<u8>,
    subject: String,
    sid: Option<String>,
    email: Option<String>,
    display_name: Option<String>,
    name: Option<String>,
    groups: Vec<String>,
    auth_time: Option<OffsetDateTime>,
    logged_in_at: Option<OffsetDateTime>,
    created_at: OffsetDateTime,
    refresh_sealed: Option<Vec<u8>>,
}

impl Db {
    /// Keeps what the provider said until the person has answered the question that the holder of `secret` is
    /// asked. The inner error says why the app could get nothing with a yes, and then nothing is kept.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn hold_app_sign_in(
        &self,
        secret: &SecretHash<PendingSecret>,
        attempt: &AppAttempt,
        person: &ProviderPerson<'_>,
        admit: Admit,
    ) -> Result<Result<(), SsoFailure>, DbError> {
        if self.setup_state().await? == SetupState::Unclaimed {
            return Ok(Err(SsoFailure::SetupRequired));
        }
        retry(|| self.hold_app_sign_in_once(secret, attempt, person, admit)).await
    }

    async fn hold_app_sign_in_once(
        &self,
        secret: &SecretHash<PendingSecret>,
        attempt: &AppAttempt,
        person: &ProviderPerson<'_>,
        admit: Admit,
    ) -> Result<Result<(), SsoFailure>, DbError> {
        let mut tx = self.write(Unnamed::SigningIn).await?;
        let AppSignIn {
            purpose,
            challenge,
            state,
            port,
        } = attempt.app;
        let who = match whom(tx.conn(), purpose, person, admit).await? {
            Ok(who) => who,
            Err(why) => return Ok(Err(why)),
        };
        sqlx::query(
            "INSERT INTO sso_app_sign_ins (id, secret_sha256, purpose, challenge, state, port, issuer, subject,
                                           sid, email, display_name, name, groups, auth_time, who, expires_at,
                                           logged_in_at, refresh_sealed)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18)",
        )
        .bind(AppSignInId::generate().0)
        .bind(secret.as_bytes())
        .bind(purpose.as_str())
        .bind(challenge.as_bytes().as_slice())
        .bind(state.as_bytes().as_slice())
        .bind(i32::from(port.get()))
        .bind(person.issuer)
        .bind(person.subject)
        .bind(person.sid)
        .bind(person.email.map(EmailAddress::as_str))
        .bind(person.display_name.map(DisplayName::as_str))
        .bind(person.name.map(DisplayName::as_str))
        .bind(person.groups)
        .bind(attempt.logged_in_at.map(OffsetDateTime::from))
        .bind(who)
        .bind(OffsetDateTime::from(attempt.began + ALL_OF_IT))
        .bind(person.logged_in_at.map(OffsetDateTime::from))
        .bind(person.refresh.map(SealedRefreshToken::as_bytes))
        .execute(tx.conn())
        .await?;
        tx.commit().await?;
        Ok(Ok(()))
    }

    /// The question that waits for `secret`.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn app_question(
        &self,
        secret: &SecretHash<PendingSecret>,
        issuer: &str,
    ) -> Result<Option<HeldAppSignIn>, DbError> {
        let row: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
            "SELECT id, purpose, who FROM sso_app_sign_ins
              WHERE secret_sha256 = $1 AND issuer = $2 AND expires_at > now()",
        )
        .bind(secret.as_bytes())
        .bind(issuer)
        .fetch_optional(&self.pool)
        .await?;
        row.map(|(id, purpose, who)| {
            Ok(HeldAppSignIn {
                id: AppSignInId(id),
                purpose: decode(purpose.as_str())?,
                who,
            })
        })
        .transpose()
    }

    /// Says yes to the question `id`, or no without a `code`. A yes lets the app in that brings this code and its
    /// own secret within a minute.
    ///
    /// A browser holds the secret of its newest question only, so an older tab answers nothing.
    ///
    /// # Errors
    ///
    /// `not_found` if this question does not wait for `secret`, or not any more. Otherwise fails if the query
    /// fails.
    pub async fn answer_app_sign_in(
        &self,
        secret: &SecretHash<PendingSecret>,
        issuer: &str,
        id: AppSignInId,
        code: Option<&SecretHash<AppSignInCode>>,
    ) -> Result<AppWaits, DbError> {
        let answer = match code {
            Some(code) => sqlx::query_as(
                "UPDATE sso_app_sign_ins
                    SET secret_sha256 = NULL, code_sha256 = $4, expires_at = now() + interval '1 minute'
                  WHERE secret_sha256 = $1 AND issuer = $2 AND id = $3 AND expires_at > now()
                 RETURNING port, state",
            )
            .bind(secret.as_bytes())
            .bind(issuer)
            .bind(id.0)
            .bind(code.as_bytes()),
            None => sqlx::query_as(
                "DELETE FROM sso_app_sign_ins
                  WHERE secret_sha256 = $1 AND issuer = $2 AND id = $3 AND expires_at > now()
                 RETURNING port, state",
            )
            .bind(secret.as_bytes())
            .bind(issuer)
            .bind(id.0),
        };
        let row: Option<(i32, Vec<u8>)> = answer.fetch_optional(&self.pool).await?;
        let (port, state) = row.ok_or(Refusal::NOTHING_TO_CONFIRM)?;
        Ok(AppWaits {
            port: read_port(port)?,
            state: bytes_of(&state)?.into(),
        })
    }

    /// Lets the app in that began this sign-in, or gives it the question about a connection. It uses the code up,
    /// also when the app is refused.
    ///
    /// # Errors
    ///
    /// Fails if a query fails. The code may be worth something then.
    pub async fn claim_app_session(
        &self,
        claim: &AppClaim<'_>,
        gets: AppGets<'_>,
    ) -> Result<AppClaimed, DbError> {
        let claimed = retry(|| self.claim_app_session_once(claim, gets)).await?;
        if let AppClaimed::By(_, SsoOutcome::Refused(_)) = &claimed {
            // What was refused was taken back, and with it that the code is used.
            self.forget_code(claim.code).await?;
        }
        Ok(claimed)
    }

    async fn claim_app_session_once(
        &self,
        claim: &AppClaim<'_>,
        gets: AppGets<'_>,
    ) -> Result<AppClaimed, DbError> {
        let mut tx = self.write(gets).await?;
        let Some(row) = take_answer(tx.conn(), claim).await? else {
            return Ok(AppClaimed::Nothing);
        };
        let is_its_own = claim.verifier.matches(&row.challenge);
        let is_for_this = row.purpose == claim.purpose.as_str() && gets.fits(claim.purpose);
        let is_from_here = row.issuer == claim.issuer;
        if !(row.in_time && is_from_here && is_its_own && is_for_this) {
            tx.commit().await?;
            return Ok(AppClaimed::Nothing);
        }
        let logged_in_at = row.auth_time.map(SystemTime::from);
        let who = row.person()?;
        let person = who.at(claim.issuer);
        let outcome = give(&mut tx, &person, logged_in_at, gets).await?;
        match outcome {
            SsoOutcome::Done(_) | SsoOutcome::Joined(..) => tx.commit().await?,
            SsoOutcome::Refused(_) => drop(tx),
        }
        Ok(AppClaimed::By(Box::new(who), outcome))
    }

    /// Uses a code up that is worth nothing to whoever brings it, whatever it was for.
    ///
    /// # Errors
    ///
    /// Fails if the query fails.
    pub async fn forget_code(&self, code: &SecretHash<AppSignInCode>) -> Result<(), DbError> {
        sqlx::query("DELETE FROM sso_app_sign_ins WHERE code_sha256 = $1")
            .bind(code.as_bytes())
            .execute(&self.pool)
            .await?;
        Ok(())
    }
}

/// Whom the question names, and whether a yes could let them in at all. It is looked at again when the app comes.
async fn whom(
    conn: &mut PgConnection,
    purpose: AppSignInPurpose,
    person: &ProviderPerson<'_>,
    admit: Admit,
) -> Result<Result<Option<String>, SsoFailure>, DbError> {
    let theirs = || person.email.map(|email| email.as_str().to_owned());
    if purpose == AppSignInPurpose::Link {
        return Ok(Ok(theirs()));
    }
    // Nobody has said yes yet, so nothing is enabled by it.
    match person.look(conn).await? {
        Known::As(user) | Known::Back(user) => {
            let email = sqlx::query_scalar("SELECT email FROM users WHERE id = $1")
                .bind(user.0)
                .fetch_one(conn)
                .await?;
            Ok(Ok(Some(email)))
        }
        Known::Disabled => Ok(Err(SsoFailure::AccountDisabled)),
        Known::Unknown => Ok(match (why_unknown(conn, person).await?, admit) {
            (why, Admit::Known) | (why @ SsoFailure::EmailTaken, _) => Err(why),
            (_, Admit::Anyone | Admit::Invited) => {
                theirs().map(Some).ok_or(SsoFailure::EmailMissing)
            }
        }),
    }
}

/// Whoever deletes the row has the code used. A second one waits for the first, and finds nothing.
async fn take_answer(
    conn: &mut PgConnection,
    claim: &AppClaim<'_>,
) -> Result<Option<AnswerRow>, DbError> {
    Ok(sqlx::query_as(
        "DELETE FROM sso_app_sign_ins WHERE code_sha256 = $1
         RETURNING expires_at > now() AS in_time, issuer, purpose, challenge, subject, sid, email, display_name, name,
                   groups, auth_time, logged_in_at, created_at, refresh_sealed",
    )
    .bind(claim.code.as_bytes())
    .fetch_optional(conn)
    .await?)
}

async fn give(
    tx: &mut WriteTx,
    person: &ProviderPerson<'_>,
    logged_in_at: Option<SystemTime>,
    gets: AppGets<'_>,
) -> Result<SsoOutcome, DbError> {
    match (gets, logged_in_at) {
        (
            AppGets::Session {
                rules,
                admit,
                session,
            },
            _,
        ) => {
            let user = match account_of(tx.conn(), person, admit).await? {
                Ok(user) => user,
                Err(why) => return Ok(SsoOutcome::Refused(why)),
            };
            let session = SsoSession {
                logged_in_at,
                ..session
            };
            end_replaced(tx, session.replaces).await?;
            let admins = rules.admin_group.as_deref();
            person.update(tx.conn(), user, admins).await?;
            begin_session(tx.conn(), person, user, rules, session).await?;
            Ok(SsoOutcome::Done(user))
        }
        (AppGets::Question { principal, secret }, Some(at)) => {
            // The same as when somebody leaves for the provider to connect their account: whoever is signed in
            // must have proven a moment ago who they are.
            let connecting = match by_session(tx.conn(), principal).await {
                Err(DbError::Refused(_)) => return Ok(SsoOutcome::Refused(SsoFailure::Expired)),
                connecting => connecting?,
            };
            hold_on(tx.conn(), secret, &connecting, person, at).await
        }
        // The schema does not let a row for a connection be without the time.
        (AppGets::Question { .. }, None) => Ok(SsoOutcome::Refused(SsoFailure::NotFresh)),
    }
}

impl AnswerRow {
    fn person(self) -> Result<AppPerson, DbError> {
        Ok(AppPerson {
            subject: self.subject,
            sid: self.sid,
            email: self.email.map(decode).transpose()?,
            display_name: self.display_name.map(decode).transpose()?,
            name: self.name.map(decode).transpose()?,
            groups: self.groups,
            logged_in_at: self.logged_in_at.map(SystemTime::from),
            said_at: self.created_at.into(),
            refresh: self.refresh_sealed.map(SealedRefreshToken::new),
        })
    }
}

fn bytes_of(column: &[u8]) -> Result<[u8; 32], DbError> {
    decode(column)
}

fn read_port(column: i32) -> Result<AppPort, DbError> {
    decode(decode::<_, u16>(column)?)
}

/// The columns of an attempt that a browser makes for the app: all of them, or none.
#[derive(sqlx::FromRow)]
pub(super) struct AppColumns {
    app_purpose: Option<String>,
    app_challenge: Option<Vec<u8>>,
    app_state: Option<Vec<u8>>,
    app_port: Option<i32>,
}

impl AppColumns {
    pub(super) fn read(self) -> Result<Option<AppSignIn>, DbError> {
        let columns = (
            self.app_purpose,
            self.app_challenge,
            self.app_state,
            self.app_port,
        );
        let (Some(purpose), Some(challenge), Some(state), Some(port)) = columns else {
            return Ok(None);
        };
        Ok(Some(AppSignIn {
            purpose: decode(purpose.as_str())?,
            challenge: AppSignInChallenge::from(bytes_of(&challenge)?),
            state: AppSignInState::from(bytes_of(&state)?),
            port: read_port(port)?,
        }))
    }
}
