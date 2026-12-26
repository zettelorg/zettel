//! A server with its provider, and the browsers between them.

use std::collections::BTreeMap;

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ConnectionId, InstanceRole, NewAccounts, PendingConnection, ProviderName, SessionState,
    SsoRedirect,
};
use zettel_oidc::{Registration, Settings};
use zettel_oidc_mock::{CLIENT_ID, MockProvider, Persona};
use zettel_server::Config;
use zettel_server::sso::{AutoRedirect, SsoConfig};
use zettel_test_support::TestDb;
use zettel_test_support::fixtures::Actor;

use crate::support::{Answer, App};

pub(super) const START: &str = "/api/auth/sso/oidc/start";
pub(super) const CALLBACK: &str = "/api/auth/sso/oidc/callback";
pub(super) const CONNECT: &str = "/api/auth/connect";
pub(super) const GROUP: &str = "zettel admins";

/// The settings of a server that uses `provider`.
pub(super) fn config(provider: &MockProvider) -> Result<Config> {
    let config = Config::for_tests();
    let sso = SsoConfig {
        settings: settings(provider, &config.public_url.link(CALLBACK))?,
        issuer: provider.issuer().to_owned(),
        client_id: CLIENT_ID.to_owned(),
        name: ProviderName::try_from("authentik".to_owned())?,
        new_accounts: NewAccounts::Invited,
        admin_group: Some(GROUP.to_owned()),
        workspaces: Vec::new(),
        session_days: 7,
        auto_redirect: AutoRedirect::Off,
    };
    Ok(Config {
        sso: Some(sso),
        ..config
    })
}

pub(super) fn settings(provider: &MockProvider, redirect_uri: &str) -> Result<Settings> {
    Ok(Settings::new(Registration {
        issuer: provider.issuer(),
        client_id: CLIENT_ID,
        client_secret: provider.client_secret(),
        scopes: "openid profile email",
        redirect_uri,
        other_audiences: &[],
    })?)
}

/// A claimed server. Ana has an account with a password there, and an account at the provider. The two
/// are connected only after [`Rig::connect`].
pub(super) struct Rig {
    pub(super) db: TestDb,
    pub(super) provider: MockProvider,
    pub(super) app: App,
    pub(super) root: Actor,
    pub(super) ana: Actor,
    pub(super) who: Persona,
}

impl Rig {
    pub(super) async fn new() -> Result<Self> {
        Self::with(|_| {}).await
    }

    pub(super) async fn with(change: impl FnOnce(&mut Config)) -> Result<Self> {
        let db = TestDb::new().await?;
        db.run("UPDATE instance_settings SET claimed_at = now()", &[])
            .await?;
        let provider = MockProvider::start().await?;
        let mut config = config(&provider)?;
        change(&mut config);
        provider.allow_redirect(&config.public_url.link(CALLBACK));
        Ok(Self {
            root: Actor::create(db.pool(), "Root", InstanceRole::Admin).await?,
            ana: Actor::create(db.pool(), "Ana", InstanceRole::User).await?,
            app: App::with_config(&db, config),
            who: Persona::new("ana"),
            provider,
            db,
        })
    }

    pub(super) async fn connect(&self, actor: &Actor, who: &Persona) -> Result<()> {
        let sql = "INSERT INTO identities (issuer, subject, user_id) VALUES ($1, $2, $3::uuid)";
        let user = actor.id.0.to_string();
        let values = [self.provider.issuer(), &who.subject, &user];
        self.db.run(sql, &values).await?;
        Ok(())
    }

    /// Everything but the last step: the browser is about to come back to this address.
    pub(super) async fn at_provider(
        &self,
        browser: &mut Browser,
        purpose: Value,
        who: &Persona,
    ) -> Result<String> {
        let answer = browser.post(&self.app, START, purpose).await?;
        let SsoRedirect { url } = answer.json()?;
        self.provider.authorize(&url, who)
    }

    /// The whole way there and back.
    pub(super) async fn go(
        &self,
        browser: &mut Browser,
        purpose: Value,
        who: &Persona,
    ) -> Result<Answer> {
        let back = self.at_provider(browser, purpose, who).await?;
        browser.follow(&self.app, &back).await
    }

    /// Says yes to the question that the browser is asked now.
    pub(super) async fn say_yes(&self, browser: &mut Browser) -> Result<Answer> {
        let question: PendingConnection = browser.get(&self.app, CONNECT).await?.json()?;
        browser.post(&self.app, CONNECT, yes(question.id)).await
    }

    pub(super) async fn count(&self, sql: &'static str) -> Result<usize> {
        Ok(self.db.texts(sql, &[]).await?.len())
    }

    /// Whoever the browser is signed in as.
    pub(super) async fn me(&self, browser: &mut Browser) -> Result<Option<zettel_api::Me>> {
        let answer = browser.get(&self.app, "/api/session").await?;
        Ok(match answer.json()? {
            SessionState::Authenticated { me } => Some(me),
            SessionState::Anonymous | SessionState::SetupRequired => None,
        })
    }
}

pub(super) fn yes(question: ConnectionId) -> Value {
    json!({ "id": question })
}

pub(super) fn sign_in(return_to: &str) -> Value {
    json!({ "purpose": "sign_in", "return_to": return_to })
}

pub(super) fn again() -> Value {
    json!({ "purpose": "again", "return_to": "/account/security" })
}

pub(super) fn link() -> Value {
    json!({ "purpose": "link" })
}

/// Keeps cookies the way a browser does, as far as these tests need it.
#[derive(Debug, Clone, Default)]
pub(super) struct Browser {
    pub(super) cookies: BTreeMap<String, String>,
}

impl Browser {
    pub(super) fn of(actor: &Actor) -> Self {
        let cookie = actor.cookie();
        let (name, value) = cookie.split_once('=').unwrap_or_default();
        Self {
            cookies: [(name.to_owned(), value.to_owned())].into(),
        }
    }

    async fn send(
        &mut self,
        app: &App,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Result<Answer> {
        let cookies: Vec<String> = self
            .cookies
            .iter()
            .map(|(name, value)| format!("{name}={value}"))
            .collect();
        let mut call = app
            .call(method, uri)
            .header(header::COOKIE, cookies.join("; "));
        if let Some(body) = body {
            call = call.json(body.to_string());
        }
        let answer = call.send().await?;
        for line in answer.headers.get_all(header::SET_COOKIE) {
            self.keep(line.to_str()?)?;
        }
        Ok(answer)
    }

    fn keep(&mut self, line: &str) -> Result<()> {
        let (pair, attributes) = line.split_once(';').context("no attributes")?;
        let (name, value) = pair.split_once('=').context("no value")?;
        if attributes.contains("Max-Age=0;") {
            self.cookies.remove(name);
        } else {
            self.cookies.insert(name.to_owned(), value.to_owned());
        }
        Ok(())
    }

    pub(super) async fn get(&mut self, app: &App, uri: &str) -> Result<Answer> {
        self.send(app, Method::GET, uri, None).await
    }

    pub(super) async fn delete(&mut self, app: &App, uri: &str) -> Result<Answer> {
        self.send(app, Method::DELETE, uri, None).await
    }

    pub(super) async fn post(&mut self, app: &App, uri: &str, body: Value) -> Result<Answer> {
        self.send(app, Method::POST, uri, Some(body)).await
    }

    /// Goes to an address on this server.
    pub(super) async fn follow(&mut self, app: &App, address: &str) -> Result<Answer> {
        let own = Config::for_tests().public_url.link("");
        let path = address.strip_prefix(&own).context("not this server")?;
        self.get(app, path).await
    }

    /// The names of the cookies of attempts.
    pub(super) fn attempts(&self) -> Vec<&str> {
        let names = self.cookies.keys().map(String::as_str);
        names
            .filter(|name| name.starts_with("zettel_sso_") && *name != "zettel_sso_connect")
            .collect()
    }
}

/// Where the callback sends the browser. Whatever else is true, it is a redirect to a page of this
/// server that nobody stores.
pub(super) fn landed(answer: &Answer) -> Result<String> {
    ensure!(answer.status == StatusCode::SEE_OTHER, "{answer:?}");
    ensure!(
        answer.headers[header::CACHE_CONTROL] == "no-store",
        "{answer:?}"
    );
    let location = answer.headers[header::LOCATION].to_str()?;
    let own = Config::for_tests().public_url.link("");
    let path = location.strip_prefix(&own).context("another server")?;
    Ok(path.to_owned())
}
