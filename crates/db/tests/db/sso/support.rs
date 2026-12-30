//! People at a provider, and browsers on their way to it.

use std::time::{Duration, SystemTime};

use anyhow::{Context as _, Result, bail};
use zettel_api::{
    ConnectionId, DisplayName, EmailAddress, InstanceRole, SessionKind, SsoFailure, UserId,
};
use zettel_db::sso::{
    Admit, AttemptState, Connecting, NewPurpose, PendingSecret, ProviderPerson, SealedRefreshToken,
    SsoOutcome, SsoPurpose, SsoRules, SsoSession,
};
use zettel_db::{ClientInfo, Db, NewSession, SecretHash, SessionPrincipal, SessionSecret};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::{Actor, ISSUER};

use crate::support::handle;

pub(super) const GROUP: &str = "zettel admins";

/// What the provider says about somebody.
#[derive(Debug, Clone)]
pub(super) struct Claims {
    pub(super) issuer: &'static str,
    pub(super) subject: String,
    pub(super) sid: Option<&'static str>,
    pub(super) email: Option<EmailAddress>,
    pub(super) name: Option<DisplayName>,
    pub(super) groups: Vec<String>,
    pub(super) logged_in_at: Option<SystemTime>,
    pub(super) refresh: Option<SealedRefreshToken>,
}

impl Claims {
    /// Somebody who has no account here.
    pub(super) fn of(name: &str) -> Result<Self> {
        let email = format!("{}@example.org", name.to_lowercase());
        Ok(Self {
            issuer: ISSUER,
            subject: format!("subject-of-{email}"),
            sid: Some("sid-1"),
            email: Some(email.try_into()?),
            name: Some(name.to_owned().try_into()?),
            groups: Vec::new(),
            logged_in_at: None,
            refresh: None,
        })
    }

    pub(super) fn in_group(mut self) -> Self {
        self.groups = vec!["everyone".to_owned(), GROUP.to_owned()];
        self
    }

    pub(super) fn person(&self) -> ProviderPerson<'_> {
        ProviderPerson {
            issuer: self.issuer,
            subject: &self.subject,
            sid: self.sid,
            email: self.email.as_ref(),
            display_name: self.name.as_ref(),
            name: self.name.as_ref(),
            groups: &self.groups,
            logged_in_at: self.logged_in_at,
            said_at: None,
            refresh: self.refresh.as_ref(),
        }
    }
}

pub(super) fn rules() -> SsoRules {
    SsoRules {
        admin_group: Some(GROUP.to_owned()),
        session_lasts: Duration::from_secs(7 * 24 * 60 * 60),
    }
}

/// The secret of a session that differs for each `n`.
pub(super) fn secret(n: u8) -> SecretHash<SessionSecret> {
    SecretHash::of(&SessionSecret::from_bytes(&[n; 32]))
}

pub(super) fn session(token: &SecretHash<SessionSecret>) -> SsoSession<'_> {
    SsoSession {
        new: NewSession {
            token,
            ip: None,
            user_agent: None,
            kind: SessionKind::Browser,
        },
        logged_in_at: None,
        replaces: None,
    }
}

pub(super) fn state(n: u8) -> SecretHash<AttemptState> {
    SecretHash::of(&AttemptState::new(&format!("state-{n}")))
}

pub(super) fn pending(n: u8) -> SecretHash<PendingSecret> {
    SecretHash::of(&PendingSecret::from_bytes(&[n; 32]))
}

pub(super) async fn by_secret(
    db: &Db,
    secret: &SecretHash<SessionSecret>,
) -> Result<Option<SessionPrincipal>> {
    Ok(db
        .principal_by_session(secret, ClientInfo::default())
        .await?)
}

pub(super) fn why(outcome: SsoOutcome) -> Option<SsoFailure> {
    match outcome {
        SsoOutcome::Done(_) | SsoOutcome::Joined(..) => None,
        SsoOutcome::Refused(why) => Some(why),
    }
}

/// A claimed server with an admin and Ana, who has a password.
pub(super) struct Server {
    pub(super) test: TestDb,
    pub(super) db: Db,
    pub(super) root: Actor,
    pub(super) ana: Actor,
}

impl Server {
    pub(super) async fn new() -> Result<Self> {
        let test = TestDb::new().await?;
        test.run("UPDATE instance_settings SET claimed_at = now()", &[])
            .await?;
        let root = Actor::create(test.pool(), "Root", InstanceRole::Admin).await?;
        let ana = Actor::create(test.pool(), "Ana", InstanceRole::User).await?;
        Ok(Self {
            db: handle(&test),
            test,
            root,
            ana,
        })
    }

    /// Ana's claims at the provider. She is connected only after [`Actor::connect`].
    pub(super) fn claims(&self) -> Result<Claims> {
        Claims::of("Ana")
    }

    pub(super) async fn sign_in(&self, claims: &Claims, admit: Admit, n: u8) -> Result<SsoOutcome> {
        let token = secret(n);
        Ok(self
            .db
            .sso_sign_in(&claims.person(), &rules(), admit, session(&token))
            .await?)
    }

    pub(super) async fn principal(&self, actor: &Actor) -> Result<SessionPrincipal> {
        let session = crate::support::session(&self.db, actor).await?;
        session.context("not signed in")
    }

    /// Ana goes to the provider to connect her account, and comes back.
    pub(super) async fn connecting(&self, purpose: NewPurpose<'_>) -> Result<Connecting> {
        self.db.begin_sso(&state(1), ISSUER, purpose).await?;
        let attempt = self.db.take_sso_attempt(&state(1), ISSUER).await?;
        match attempt.context("no attempt")?.purpose {
            SsoPurpose::Link(connecting) | SsoPurpose::PasswordLink(connecting) => Ok(connecting),
            other @ (SsoPurpose::SignIn(_)
            | SsoPurpose::Again(_)
            | SsoPurpose::Invite(_)
            | SsoPurpose::App(_)) => {
                bail!("{other:?}")
            }
        }
    }

    pub(super) async fn hold(
        &self,
        connecting: &Connecting,
        claims: &Claims,
    ) -> Result<SsoOutcome> {
        Ok(self
            .db
            .hold_connection(&pending(1), connecting, &claims.person(), SystemTime::now())
            .await?)
    }

    /// The id of the only question there is.
    pub(super) async fn question(&self) -> Result<ConnectionId> {
        let ids = self
            .test
            .texts("SELECT id::text FROM sso_pending_links", &[]);
        let id = ids.await?.pop().flatten().context("no question")?;
        Ok(ConnectionId(id.parse()?))
    }

    pub(super) async fn count(&self, sql: &'static str) -> Result<usize> {
        Ok(self.test.texts(sql, &[]).await?.len())
    }

    /// `action name`, in the order it happened.
    pub(super) async fn log(&self) -> Result<Vec<String>> {
        let sql = "SELECT l.action || ' ' || s.display_name
                          || CASE WHEN l.actor_id = l.subject_id THEN '' ELSE ' by another' END
                     FROM instance_audit_log l JOIN users s ON s.id = l.subject_id ORDER BY l.id";
        Ok(self
            .test
            .texts(sql, &[])
            .await?
            .into_iter()
            .flatten()
            .collect())
    }
}

pub(super) fn user(outcome: SsoOutcome) -> Result<UserId> {
    match outcome {
        SsoOutcome::Done(user) | SsoOutcome::Joined(user, _) => Ok(user),
        SsoOutcome::Refused(why) => bail!("refused: {why:?}"),
    }
}

/// The same numbers for the same seed (SplitMix64).
pub(super) struct Chance(u64);

impl Chance {
    pub(super) fn new(seed: u64) -> Self {
        Self(seed)
    }

    pub(super) fn below(&mut self, most: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (mixed ^ (mixed >> 31)) % most
    }

    pub(super) fn pick<T: Copy, const N: usize>(&mut self, all: &[T; N]) -> T {
        let at = self.below(u64::try_from(N).unwrap_or(1));
        all[usize::try_from(at).unwrap_or_default()]
    }
}
