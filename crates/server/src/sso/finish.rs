//! What an attempt leads to, once the provider has said who it is.

use std::time::{Instant, SystemTime};

use zettel_api::{InviteToken, NewAccounts, ReturnPath, SsoFailure, UserId, WorkspaceSlug};
use zettel_db::sso::{
    Admit, Connecting, PendingSecret, SsoAttempt, SsoOutcome, SsoPurpose, SsoSession,
};
use zettel_db::{DbError, SecretHash, SessionSecret};
use zettel_oidc::{Answer, FreshLogin, Login, Returned, SignIn};

use super::landing::Landing;
use super::person::{Newcomer, wanted};
use super::provider::SsoProviderState;
use super::start::FRESH;
use super::{cookie, logouts};
use crate::app_error::AppError;
use crate::auth::random_bytes;
use crate::http::Client;
use crate::{ApiError, AppState};

/// Everything that finishing an attempt needs.
pub(super) struct Finish<'a> {
    pub(super) state: &'a AppState,
    pub(super) provider: &'a SsoProviderState,
    /// The session that this browser has now.
    pub(super) replaced: Option<&'a SecretHash<SessionSecret>>,
    pub(super) client: &'a Client,
    pub(super) began: Instant,
}

/// Logs the cause, as for any other request that fails.
pub(super) fn server_trouble(error: impl Into<AppError>) -> SsoFailure {
    let _logged = ApiError::from(error.into());
    SsoFailure::ServerTrouble
}

fn provider_trouble(error: &zettel_oidc::Error) -> SsoFailure {
    // Its text holds no secret and nothing that a request sent.
    tracing::warn!(%error, "a sign-in through the provider failed");
    match error {
        zettel_oidc::Error::Unavailable(_) => SsoFailure::ProviderUnavailable,
        zettel_oidc::Error::Refused(_) | zettel_oidc::Error::Invalid(_) => {
            SsoFailure::ProviderRefused
        }
    }
}

impl Finish<'_> {
    /// Each purpose goes with one kind of attempt, and which kind this is comes from the browser's
    /// secret. If the row says another, something is wrong with one of them.
    pub(super) async fn with(
        &self,
        attempt: SsoAttempt,
        answer: Option<Answer<'_>>,
        code: &str,
        issuer: Option<&str>,
    ) -> Result<Landing, SsoFailure> {
        match (attempt.purpose, answer) {
            (SsoPurpose::SignIn(path), Some(Answer::AnyLogin(returned))) => {
                let it = self.redeem(returned, code, issuer).await?;
                self.sign_in(path, Newcomer::new(it.person), None).await
            }
            (SsoPurpose::Again(path), Some(Answer::FreshLogin(returned))) => {
                let it = self.redeem(returned, code, issuer).await?;
                let at = require_fresh(&it, attempt.began)?;
                self.sign_in(path, Newcomer::new(it.person), Some(at)).await
            }
            (SsoPurpose::Invite(invite), Some(Answer::AnyLogin(returned))) => {
                let it = self.redeem(returned, code, issuer).await?;
                self.accept(&invite, &Newcomer::new(it.person)).await
            }
            (
                SsoPurpose::Link(connecting) | SsoPurpose::PasswordLink(connecting),
                Some(Answer::FreshLogin(returned)),
            ) => {
                let it = self.redeem(returned, code, issuer).await?;
                let at = require_fresh(&it, attempt.began)?;
                self.ask(&connecting, Newcomer::new(it.person), at).await
            }
            (SsoPurpose::SignIn(_) | SsoPurpose::Invite(_), Some(Answer::FreshLogin(_)) | None)
            | (
                SsoPurpose::Again(_) | SsoPurpose::Link(_) | SsoPurpose::PasswordLink(_),
                Some(Answer::AnyLogin(_)) | None,
            ) => Err(SsoFailure::Expired),
        }
    }

    async fn redeem<L: Login>(
        &self,
        returned: Returned<'_, L>,
        code: &str,
        issuer: Option<&str>,
    ) -> Result<SignIn<L>, SsoFailure> {
        let answer = self.provider.client().redeem(returned, code, issuer).await;
        answer.map_err(|error| provider_trouble(&error))
    }

    async fn sign_in(
        &self,
        path: ReturnPath,
        newcomer: Newcomer,
        logged_in_at: Option<SystemTime>,
    ) -> Result<Landing, SsoFailure> {
        let config = self.provider.config();
        let secret = SessionSecret::from_bytes(&random_bytes().map_err(server_trouble)?);
        let token = SecretHash::of(&secret);
        let session = self.session(&token, logged_in_at);
        let admit = match config.new_accounts {
            NewAccounts::Invited => Admit::Known,
            NewAccounts::Anyone => Admit::Anyone,
        };
        let person = newcomer.at(&config.issuer);
        let rules = self.provider.rules();
        let signed_in = self.state.db().sso_sign_in(&person, &rules, admit, session);
        let (user, _) = self.settled(signed_in.await, &newcomer).await?;
        self.join_by_group(user, &newcomer).await;
        Ok(Landing::at(path, self.state.session_cookie().set(&secret)))
    }

    async fn accept(
        &self,
        invite: &SecretHash<InviteToken>,
        newcomer: &Newcomer,
    ) -> Result<Landing, SsoFailure> {
        let secret = SessionSecret::from_bytes(&random_bytes().map_err(server_trouble)?);
        let token = SecretHash::of(&secret);
        let session = self.session(&token, None);
        let person = newcomer.at(&self.provider.config().issuer);
        let rules = self.provider.rules();
        let db = self.state.db();
        let joined = db.sso_accept_invite(&person, &rules, invite, session);
        let (user, slug) = self.settled(joined.await, newcomer).await?;
        self.join_by_group(user, newcomer).await;
        let path = slug.map_or_else(|| "/".to_owned(), |slug| format!("/w/{}", slug.as_str()));
        Ok(Landing::at(path, self.state.session_cookie().set(&secret)))
    }

    fn session<'b>(
        &'b self,
        token: &'b SecretHash<SessionSecret>,
        logged_in_at: Option<SystemTime>,
    ) -> SsoSession<'b> {
        SsoSession {
            new: self.client.new_session(token),
            logged_in_at,
            replaces: self.replaced,
        }
    }

    /// Before the person sees the app, which would be empty without a workspace. A failure does not
    /// keep them out: the next sign-in tries again.
    async fn join_by_group(&self, user: UserId, newcomer: &Newcomer) {
        let person = newcomer.at("");
        let wanted = wanted(&self.provider.config().workspaces, person.groups);
        if wanted.is_empty() {
            return;
        }
        match self.state.db().join_by_group(user, &wanted).await {
            Ok(unknown) => {
                for slug in unknown {
                    let slug = slug.as_str();
                    tracing::warn!(
                        slug,
                        "ZETTEL_OIDC_WORKSPACES names no workspace of this server"
                    );
                }
            }
            Err(error) => {
                server_trouble(error);
            }
        }
    }

    /// Connects nothing: the person first sees both addresses.
    async fn ask(
        &self,
        connecting: &Connecting,
        newcomer: Newcomer,
        logged_in_at: SystemTime,
    ) -> Result<Landing, SsoFailure> {
        let cookie = cookie::of_question(self.state).ok_or(SsoFailure::ServerTrouble)?;
        let secret = PendingSecret::from_bytes(&random_bytes().map_err(server_trouble)?);
        let hash = SecretHash::of(&secret);
        let person = newcomer.at(&self.provider.config().issuer);
        let db = self.state.db();
        let held = db.hold_connection(&hash, connecting, &person, logged_in_at);
        self.settled(held.await, &newcomer).await?;
        Ok(Landing::at_question(cookie.set(secret.expose())))
    }

    /// Whether what was just stored may stay. If the provider ended the session meanwhile, its message
    /// may have found nothing to end, so it is followed once more. The browser gets no cookie then.
    async fn settled(
        &self,
        outcome: Result<SsoOutcome, DbError>,
        newcomer: &Newcomer,
    ) -> Result<(UserId, Option<WorkspaceSlug>), SsoFailure> {
        let (user, slug) = match outcome.map_err(server_trouble)? {
            SsoOutcome::Done(user) => (user, None),
            SsoOutcome::Joined(user, slug) => (user, Some(slug)),
            SsoOutcome::Refused(why) => {
                tracing::info!(why = why.as_str(), "nobody was signed in");
                return Err(why);
            }
        };
        let missed = self.provider.logouts.since(self.began, &newcomer.person);
        if missed.is_empty() {
            tracing::info!(user = %user.0, "somebody came back from the provider");
            return Ok((user, slug));
        }
        let issuer = &self.provider.config().issuer;
        let mut count = 0;
        for logout in missed {
            let ended = logouts::ended(&logout.ended);
            let db = self.state.db();
            let again = db.end_provider_sessions(issuer, ended, logout.issued_at);
            count += again.await.map_err(server_trouble)?;
        }
        if count == 0 {
            // They were written before this session began, and only arrived late.
            return Ok((user, slug));
        }
        tracing::info!(user = %user.0, "the session at the provider ended during the sign-in");
        Err(SsoFailure::Expired)
    }
}

/// The browser can take the wish for a new login out of the address, so only its time is proof.
fn require_fresh(
    sign_in: &SignIn<FreshLogin>,
    began: SystemTime,
) -> Result<SystemTime, SsoFailure> {
    if sign_in.is_fresh(began, FRESH) {
        return Ok(sign_in.logged_in_at);
    }
    tracing::info!("the provider did not ask for a new login");
    Err(SsoFailure::NotFresh)
}
