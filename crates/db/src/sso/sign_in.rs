//! Signing in as somebody the provider knows.

use std::time::{Duration, SystemTime};

use sqlx::PgConnection;
use time::OffsetDateTime;
use zettel_api::{EmailAddress, SsoFailure, UserId, WorkspaceSlug};

use super::asking::keep_token;
use super::person::{Known, ProviderPerson};
use crate::identity::sessions::{end_replaced, insert_session};
use crate::once::Unnamed;
use crate::write::retry;
use crate::{
    Actor, Db, DbError, InstanceAudit, NewSession, SESSION_LIFETIME, SecretHash, SessionSecret,
    SetupState,
};

/// What this server makes of what the provider says.
#[derive(Debug, Clone)]
pub struct SsoRules {
    /// Members of this group are admins of the server.
    pub admin_group: Option<String>,
    /// How long a session that begins at the provider lasts, at most as long as any other. In whole
    /// seconds.
    pub session_lasts: Duration,
}

/// Who gets in without an account that is connected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Admit {
    /// Nobody.
    Known,
    /// Everyone the provider lets through. They get an account, and have let themselves in.
    Anyone,
    /// Whoever holds an invite. They get an account, and it is for the invite to say what they are here.
    Invited,
}

/// A session about to begin at the provider.
#[derive(Debug, Clone, Copy)]
pub struct SsoSession<'a> {
    pub new: NewSession<'a>,
    /// When the person logged in at the provider, if that was asked for and proven.
    pub logged_in_at: Option<SystemTime>,
    /// The session that the browser had. It ends.
    pub replaces: Option<&'a SecretHash<SessionSecret>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SsoOutcome {
    Done(UserId),
    /// Signed in, and in the workspace of the invite.
    Joined(UserId, WorkspaceSlug),
    Refused(SsoFailure),
}

impl Db {
    /// Signs somebody in through the provider, in one transaction. A refusal changes nothing.
    ///
    /// The provider's group makes them an admin in this session, or no longer does. Their name follows the
    /// provider unless they have changed it here. What else their groups give them is for
    /// [`Db::follow_groups`], which comes next.
    ///
    /// # Errors
    ///
    /// Fails if a query fails.
    pub async fn sso_sign_in(
        &self,
        person: &ProviderPerson<'_>,
        rules: &SsoRules,
        admit: Admit,
        session: SsoSession<'_>,
    ) -> Result<SsoOutcome, DbError> {
        if self.setup_state().await? == SetupState::Unclaimed {
            return Ok(SsoOutcome::Refused(SsoFailure::SetupRequired));
        }
        retry(|| self.sso_sign_in_once(person, rules, admit, session)).await
    }

    async fn sso_sign_in_once(
        &self,
        person: &ProviderPerson<'_>,
        rules: &SsoRules,
        admit: Admit,
        session: SsoSession<'_>,
    ) -> Result<SsoOutcome, DbError> {
        let mut tx = self.write(Unnamed::SigningIn).await?;
        let user = match account_of(tx.conn(), person, admit).await? {
            Ok(user) => user,
            Err(why) => return Ok(SsoOutcome::Refused(why)),
        };
        end_replaced(&mut tx, session.replaces).await?;
        person
            .update(tx.conn(), user, rules.admin_group.as_deref())
            .await?;
        begin_session(tx.conn(), person, user, rules, session).await?;
        tx.commit().await?;
        Ok(SsoOutcome::Done(user))
    }
}

/// The person's account, locked, or a new one.
pub(super) async fn account_of(
    conn: &mut PgConnection,
    person: &ProviderPerson<'_>,
    admit: Admit,
) -> Result<Result<UserId, SsoFailure>, DbError> {
    match person.find(conn).await? {
        Known::As(user) | Known::Back(user) => Ok(Ok(user)),
        Known::Disabled => Ok(Err(SsoFailure::AccountDisabled)),
        Known::Unknown if person.is_listed_as_gone(conn).await? => {
            Ok(Err(SsoFailure::AccountDisabled))
        }
        Known::Unknown => match admit {
            Admit::Known => Ok(Err(why_unknown(conn, person).await?)),
            Admit::Anyone => create_account(conn, person, Some(BY_PROVIDER), Told::AtASignIn).await,
            Admit::Invited => create_account(conn, person, None, Told::AtASignIn).await,
        },
    }
}

/// An account for somebody whom the provider tells this server about by itself, before they have ever signed in. `None` if
/// there can be none, as when somebody else has their address.
pub(super) async fn account_for(
    conn: &mut PgConnection,
    person: &ProviderPerson<'_>,
) -> Result<Option<UserId>, DbError> {
    let made = create_account(conn, person, Some(BY_PROVIDER), Told::ByItself).await?;
    Ok(made.ok())
}

/// Somebody who has an account with a password has to be told so, and not to ask for an invite. That the
/// address is in use here is told to somebody who has it at the provider.
pub(super) async fn why_unknown(
    conn: &mut PgConnection,
    person: &ProviderPerson<'_>,
) -> Result<SsoFailure, DbError> {
    let is_taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM users WHERE email = $1)")
        .bind(person.email.map(EmailAddress::as_str))
        .fetch_one(conn)
        .await?;
    Ok(if is_taken {
        SsoFailure::EmailTaken
    } else {
        SsoFailure::NoAccount
    })
}

/// A word of `users.let_in`: see `tenancy/new_workspaces.rs`.
const BY_PROVIDER: &str = "by_provider";

/// How the provider came to say who somebody is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Told {
    /// The person signs in.
    AtASignIn,
    /// It told this server about them, and nobody is there.
    ByItself,
}

/// Makes an account without a password.
///
/// An address that an account has already is never connected by itself, even if the provider vouches
/// for it: whoever can change it there would get into the account here.
async fn create_account(
    conn: &mut PgConnection,
    person: &ProviderPerson<'_>,
    let_in: Option<&'static str>,
    told: Told,
) -> Result<Result<UserId, SsoFailure>, DbError> {
    let (Some(email), Some(name)) = (person.email, person.display_name) else {
        return Ok(Err(SsoFailure::EmailMissing));
    };
    let user = UserId::generate();
    // Waits for somebody else who takes the address at this moment.
    let added = sqlx::query(
        "INSERT INTO users (id, email, display_name, let_in) VALUES ($1, $2, $3, $4)
         ON CONFLICT (email) DO NOTHING",
    )
    .bind(user.0)
    .bind(email.as_str())
    .bind(name.as_str())
    .bind(let_in)
    .execute(&mut *conn)
    .await?;
    if added.rows_affected() == 0 {
        // It may have been this very person, in another tab.
        return Ok(match person.find(conn).await? {
            Known::As(user) | Known::Back(user) => Ok(user),
            Known::Disabled => Err(SsoFailure::AccountDisabled),
            Known::Unknown => Err(SsoFailure::EmailTaken),
        });
    }
    if !person.connect(conn, user, Some(name)).await? {
        // The other tab was first, and the provider has changed the address in between.
        return Ok(Err(SsoFailure::Expired));
    }
    let by = match told {
        Told::AtASignIn => Actor::Account(user),
        Told::ByItself => Actor::Provider,
    };
    InstanceAudit::SsoAccountCreated { user }
        .record(conn, by)
        .await?;
    Ok(Ok(user))
}

/// Starts a session that belongs to the provider's, and keeps what the provider can be asked with about the person
/// from then on. Every way in goes through here, so nobody gets in whom nobody asks about. The caller has locked the
/// account, and ended the session that this one replaces.
pub(super) async fn begin_session(
    conn: &mut PgConnection,
    person: &ProviderPerson<'_>,
    user: UserId,
    rules: &SsoRules,
    session: SsoSession<'_>,
) -> Result<(), DbError> {
    keep_token(&mut *conn, user, person).await?;
    let id = insert_session(&mut *conn, user, session.new).await?;
    sqlx::query("UPDATE sessions SET expires_at = now() + $2 WHERE id = $1")
        .bind(id.0)
        .bind(rules.session_lasts.min(SESSION_LIFETIME))
        .execute(&mut *conn)
        .await?;
    sqlx::query(
        "INSERT INTO sso_sessions (session_id, issuer, subject, sid, auth_time)
         VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(id.0)
    .bind(person.issuer)
    .bind(person.subject)
    .bind(person.sid)
    .bind(session.logged_in_at.map(OffsetDateTime::from))
    .execute(conn)
    .await?;
    Ok(())
}
