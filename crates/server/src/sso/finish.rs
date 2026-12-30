//! What an attempt leads to, once the provider has said who it is.

use std::time::{Instant, SystemTime};

use zettel_api::{InviteToken, NewAccounts, ReturnPath, SsoFailure, UserId, WorkspaceSlug};
use zettel_db::sso::{
    Admit, Connecting, GroupRules, KnownGroups, PendingSecret, SsoAttempt, SsoOutcome, SsoPurpose,
    SsoSession, Unknown,
};
use zettel_db::{DbError, SecretHash, SessionSecret};
use zettel_oidc::{Answer, FreshLogin, Groups, Login, Person, RefreshToken, Returned, SignIn};

use super::landing::Landing;
use super::person::Newcomer;
use super::provider::SsoProviderState;
use super::start::FRESH;
use super::{cookie, logouts, tokens};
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

/// What somebody brings back from the provider.
pub(super) struct Attempt<'a> {
    pub(super) began: SystemTime,
    pub(super) answer: Option<Answer<'a>>,
    pub(super) code: &'a str,
    pub(super) issuer: Option<&'a str>,
}

impl<'a> Finish<'a> {
    /// What begins now.
    pub(super) fn new(
        state: &'a AppState,
        provider: &'a SsoProviderState,
        replaced: Option<&'a SecretHash<SessionSecret>>,
        client: &'a Client,
    ) -> Self {
        Self {
            state,
            provider,
            replaced,
            client,
            began: Instant::now(),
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
                self.sign_in(path, self.newcomer(it.person, it.refresh), None)
                    .await
            }
            (SsoPurpose::Again(path), Some(Answer::FreshLogin(returned))) => {
                let it = self.redeem(returned, code, issuer).await?;
                let at = require_fresh(&it, attempt.began)?;
                self.sign_in(path, self.newcomer(it.person, it.refresh), Some(at))
                    .await
            }
            (SsoPurpose::Invite(invite), Some(Answer::AnyLogin(returned))) => {
                let it = self.redeem(returned, code, issuer).await?;
                self.accept(&invite, &self.newcomer(it.person, it.refresh))
                    .await
            }
            (
                SsoPurpose::Link(connecting) | SsoPurpose::PasswordLink(connecting),
                Some(Answer::FreshLogin(returned)),
            ) => {
                let it = self.redeem(returned, code, issuer).await?;
                let at = require_fresh(&it, attempt.began)?;
                self.ask(&connecting, self.newcomer(it.person, it.refresh), at)
                    .await
            }
            (SsoPurpose::App(app), answer) => {
                let attempt = Attempt {
                    began: attempt.began,
                    answer,
                    code,
                    issuer,
                };
                self.ask_for_app(app, attempt).await
            }
            (SsoPurpose::SignIn(_) | SsoPurpose::Invite(_), Some(Answer::FreshLogin(_)) | None)
            | (
                SsoPurpose::Again(_) | SsoPurpose::Link(_) | SsoPurpose::PasswordLink(_),
                Some(Answer::AnyLogin(_)) | None,
            ) => Err(SsoFailure::Expired),
        }
    }

    /// With what the provider can be asked with about them again, if it gave something for that. If it cannot be sealed,
    /// they sign in all the same.
    pub(super) fn newcomer(&self, person: Person, refresh: Option<RefreshToken>) -> Newcomer {
        if person.profile.groups == Groups::Malformed {
            tracing::warn!(
                "the provider's `groups` is not a list of names, so nobody is an admin by it"
            );
        }
        let sealed = self.provider.vault().zip(refresh);
        let sealed =
            sealed.map(|(vault, token)| tokens::seal(vault, &token, person.subject.as_str()));
        let sealed = sealed.transpose().unwrap_or_else(|error| {
            tracing::error!(?error, "what the provider can be asked with was not kept");
            None
        });
        Newcomer::new(person, sealed)
    }

    pub(super) async fn redeem<L: Login>(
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
        let admit = self.admit();
        let person = newcomer.at(&config.issuer);
        let rules = self.provider.rules();
        let signed_in = self.state.db().sso_sign_in(&person, &rules, admit, session);
        let (user, _) = self.settled(signed_in.await, &newcomer).await?;
        self.follow_groups(user, &newcomer, &token).await?;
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
        self.follow_groups(user, newcomer, &token).await?;
        let path = slug.map_or_else(|| "/".to_owned(), |slug| format!("/w/{}", slug.as_str()));
        Ok(Landing::at(path, self.state.session_cookie().set(&secret)))
    }

    /// Who gets in without an invite.
    pub(super) fn admit(&self) -> Admit {
        match self.provider.config().new_accounts {
            NewAccounts::Invited => Admit::Known,
            NewAccounts::Anyone => Admit::Anyone,
        }
    }

    pub(super) fn session<'b>(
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

    /// Before the person sees the app, which would be empty without a workspace, and before the browser gets
    /// its cookie. If a rule could have taken something away and this failed, they are not let in: they would
    /// keep what their groups no longer give. Otherwise the next sign-in tries again.
    pub(super) async fn follow_groups(
        &self,
        user: UserId,
        newcomer: &Newcomer,
        token: &SecretHash<SessionSecret>,
    ) -> Result<(), SsoFailure> {
        let db = self.state.db();
        let settings = self.provider.config().group_rules();
        let all = match db.sso_rules_with(settings).await {
            Ok(all) => all,
            // Nobody knows whether one of them would take something away.
            Err(error) => {
                let failure = server_trouble(error);
                db.end_session(token).await.map_err(server_trouble)?;
                return Err(failure);
            }
        };
        let rules = all.rules();
        if rules.is_empty() {
            return Ok(());
        }
        let groups = known_groups(user, newcomer, rules);
        match db.follow_all_rules(user, (settings, &all), groups).await {
            Ok(unknown) => {
                warn_of(&unknown);
                Ok(())
            }
            Err(error) => {
                let failure = server_trouble(error);
                if groups.is_none() || !rules.take_away() {
                    return Ok(());
                }
                db.end_session(token).await.map_err(server_trouble)?;
                Err(failure)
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
    pub(super) async fn settled(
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
        if self.has_ended_meanwhile(newcomer).await? {
            return Err(SsoFailure::Expired);
        }
        tracing::info!(user = %user.0, "somebody came back from the provider");
        Ok((user, slug))
    }

    /// Follows the messages about this person once more that came since this began, and says whether they ended
    /// what was just stored.
    pub(super) async fn has_ended_meanwhile(
        &self,
        newcomer: &Newcomer,
    ) -> Result<bool, SsoFailure> {
        let missed = self.provider.logouts.since(self.began, newcomer);
        let issuer = &self.provider.config().issuer;
        let mut count = 0;
        for logout in missed {
            let ended = logouts::ended(&logout.ended);
            let db = self.state.db();
            let again = db.end_provider_sessions(issuer, ended, logout.issued_at);
            count += again.await.map_err(server_trouble)?;
        }
        // Otherwise they were written before this session began, and only arrived late.
        if count > 0 {
            tracing::info!("the session at the provider ended during the sign-in");
        }
        Ok(count > 0)
    }
}

fn warn_of(unknown: &Unknown) {
    for slug in &unknown.workspaces {
        let slug = slug.as_str();
        tracing::warn!(
            slug,
            "a rule for single sign-on names no workspace of this server"
        );
    }
    for rule in &unknown.groups {
        tracing::warn!(%rule, "a rule for single sign-on names no group of that workspace: somebody has to make it");
    }
}

/// `None` if the provider does not say, which has its line in the log if there is a rule that would want to know.
fn known_groups<'a>(
    user: UserId,
    newcomer: &'a Newcomer,
    rules: GroupRules<'_>,
) -> Option<KnownGroups<'a>> {
    match newcomer.groups() {
        Ok(groups) => Some(groups),
        Err(said) => {
            if rules.name_a_group() {
                tracing::warn!(
                    user = %user.0,
                    said,
                    "the provider does not say which groups somebody is in, so no rule for a group changes \
                     anything for them"
                );
            }
            None
        }
    }
}

/// The browser can take the wish for a new login out of the address, so only its time is proof.
pub(super) fn require_fresh(
    sign_in: &SignIn<FreshLogin>,
    began: SystemTime,
) -> Result<SystemTime, SsoFailure> {
    if sign_in.is_fresh(began, FRESH) {
        return Ok(sign_in.logged_in_at);
    }
    tracing::info!("the provider did not ask for a new login");
    Err(SsoFailure::NotFresh)
}
