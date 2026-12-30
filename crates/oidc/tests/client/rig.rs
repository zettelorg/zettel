//! A provider, a client registered there, and the browser between them.

use anyhow::{Context as _, Result, bail, ensure};
use url::Url;
use zettel_oidc::{
    Answer, AnyLogin, AttemptSecret, Client, Error, FreshLogin, MaxAge, Registration, Returned,
    Settings, SignIn,
};
use zettel_oidc_mock::{CLIENT_ID, Misbehaviour, MockProvider, Persona};

pub(crate) const FRESH: FreshLogin = FreshLogin(MaxAge::THIRTY_SECONDS);
pub(crate) const REDIRECT: &str = "https://notes.example.test/api/auth/sso/oidc/callback";

pub(crate) struct Rig {
    pub(crate) provider: MockProvider,
    pub(crate) client: Client,
    pub(crate) who: Persona,
}

/// What a browser brings back.
pub(crate) struct Callback {
    pub(crate) code: String,
    pub(crate) state: String,
    pub(crate) issuer: Option<String>,
}

impl Callback {
    pub(crate) fn read(address: &str) -> Result<Self> {
        let url = Url::parse(address)?;
        let field = |name: &str| {
            let mut pairs = url.query_pairs();
            pairs
                .find(|(key, _)| key == name)
                .map(|(_, value)| value.to_string())
        };
        Ok(Self {
            code: field("code").context("no code")?,
            state: field("state").context("no state")?,
            issuer: field("iss"),
        })
    }
}

pub(crate) fn any<'a>(attempt: &'a AttemptSecret, state: &str) -> Result<Returned<'a, AnyLogin>> {
    match attempt.answer(state) {
        Some(Answer::AnyLogin(returned)) => Ok(returned),
        Some(Answer::FreshLogin(_)) | None => bail!("not the state of this attempt"),
    }
}

pub(crate) fn client(provider: &MockProvider, other_audiences: &[&str]) -> Result<Client> {
    made(provider, "openid profile email", other_audiences)
}

/// A client that asks for these scopes.
pub(crate) fn client_asking(provider: &MockProvider, scopes: &str) -> Result<Client> {
    made(provider, scopes, &[])
}

fn made(provider: &MockProvider, scopes: &str, other_audiences: &[&str]) -> Result<Client> {
    Ok(Client::new(Settings::new(Registration {
        issuer: provider.issuer(),
        client_id: CLIENT_ID,
        client_secret: provider.client_secret(),
        scopes,
        redirect_uri: REDIRECT,
        other_audiences,
    })?))
}

impl Rig {
    pub(crate) async fn new() -> Result<Self> {
        let provider = MockProvider::start().await?;
        provider.allow_redirect(REDIRECT);
        Ok(Self {
            client: client(&provider, &[])?,
            provider,
            who: Persona::new("ana"),
        })
    }

    /// The same provider and a client that has not seen it yet.
    pub(crate) fn forget(&mut self) -> Result<()> {
        self.client = client(&self.provider, &[])?;
        Ok(())
    }

    /// The whole way of an ordinary sign-in. The outer error is a fault of the test.
    pub(crate) async fn sign_in(&self) -> Result<Result<SignIn<AnyLogin>, Error>> {
        let attempt = AttemptSecret::random().context("no randomness")?;
        let authorization = match self.client.authorization(&attempt, AnyLogin).await {
            Ok(authorization) => authorization,
            Err(error) => return Ok(Err(error)),
        };
        let back = self
            .provider
            .authorize(authorization.url.as_str(), &self.who)?;
        let back = Callback::read(&back)?;
        let returned = any(&attempt, &back.state)?;
        let issuer = back.issuer.as_deref();
        Ok(self.client.redeem(returned, &back.code, issuer).await)
    }

    /// The whole way of a sign-in that asks for a new login.
    pub(crate) async fn sign_in_again(&self) -> Result<Result<SignIn<FreshLogin>, Error>> {
        let attempt = AttemptSecret::random().context("no randomness")?;
        let authorization = self.client.authorization(&attempt, FRESH).await?;
        let back = self
            .provider
            .authorize(authorization.url.as_str(), &self.who)?;
        let back = Callback::read(&back)?;
        let Some(Answer::FreshLogin(returned)) = attempt.answer(&back.state) else {
            bail!("not the state of this attempt");
        };
        Ok(self.client.redeem(returned, &back.code, None).await)
    }

    /// The error of a sign-in while the provider breaks these rules. No error may contain anything
    /// confidential, so every test that expects one goes through here.
    pub(crate) async fn refusal(&self, rules: &[Misbehaviour]) -> Result<Error> {
        self.provider.behave();
        for rule in rules {
            self.provider.misbehave(rule.clone());
        }
        let outcome = self.sign_in().await?;
        self.provider.behave();
        match outcome {
            Ok(_) => bail!("accepted: {rules:?}"),
            Err(error) => {
                self.check_text(&format!("{error} {error:?}"))?;
                Ok(error)
            }
        }
    }

    /// The beginning of a secret is as bad as all of it.
    pub(crate) fn check_text(&self, text: &str) -> Result<()> {
        let mut private = self.provider.secrets();
        private.extend([self.who.email.clone(), self.who.subject.clone()]);
        for secret in private {
            let beginning: String = secret.chars().take(10).collect();
            // Callback addresses all begin with the redirect address, which is public.
            let shown = !beginning.starts_with("https://") && text.contains(&beginning);
            ensure!(!shown && !text.contains(&secret), "{secret} is in: {text}");
        }
        Ok(())
    }
}
