//! A server with its provider, and the browsers between them.

use anyhow::{Context as _, Result, ensure};
use axum::http::{Method, StatusCode, header};
use serde_json::{Value, json};
use zettel_api::{
    ChangeKey, ConnectionId, InstanceRole, NewAccounts, PendingConnection, ProviderName,
    SessionState, SsoRedirect,
};
use zettel_db::Db;
use zettel_oidc::{Registration, Settings};
use zettel_oidc_mock::{CLIENT_ID, MockProvider, Persona};
use zettel_server::sso::{AutoRedirect, SsoConfig};
use zettel_server::{AppState, Config};
use zettel_test_support::fixtures::Actor;
use zettel_test_support::{Cookies, TestDb};

use crate::support::{Answer, App};

pub(super) const START: &str = "/api/auth/sso/oidc/start";
pub(super) const CALLBACK: &str = "/api/auth/sso/oidc/callback";
pub(super) const CONNECT: &str = "/api/auth/connect";
pub(super) const GROUP: &str = "zettel admins";

/// The settings of a server that uses `provider`.
pub(super) fn config(provider: &MockProvider) -> Result<Config> {
    let config = Config::for_tests();
    let sso = SsoConfig {
        settings: settings(provider, &config.public_url.link(CALLBACK), SCOPES)?,
        issuer: provider.issuer().to_owned(),
        client_id: CLIENT_ID.to_owned(),
        name: ProviderName::try_from("authentik".to_owned())?,
        new_accounts: NewAccounts::Invited,
        admin_group: Some(GROUP.to_owned()),
        workspaces: Vec::new(),
        groups: Vec::new(),
        session_days: 7,
        auto_redirect: AutoRedirect::Off,
    };
    Ok(Config {
        sso: Some(sso),
        ..config
    })
}

pub(super) const SCOPES: &str = "openid profile email";

pub(super) fn settings(
    provider: &MockProvider,
    redirect_uri: &str,
    scopes: &str,
) -> Result<Settings> {
    Ok(Settings::new(Registration {
        issuer: provider.issuer(),
        client_id: CLIENT_ID,
        client_secret: provider.client_secret(),
        scopes,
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
    /// What the app has.
    pub(super) state: AppState,
    pub(super) root: Actor,
    pub(super) ana: Actor,
    pub(super) who: Persona,
}

impl Rig {
    pub(super) async fn new() -> Result<Self> {
        Self::with(|_| {}).await
    }

    pub(super) async fn with(change: impl FnOnce(&mut Config)) -> Result<Self> {
        Self::asking_for(SCOPES, change).await
    }

    /// The same with other scopes.
    pub(super) async fn asking_for(scopes: &str, change: impl FnOnce(&mut Config)) -> Result<Self> {
        let db = TestDb::new().await?;
        db.run("UPDATE instance_settings SET claimed_at = now()", &[])
            .await?;
        let provider = MockProvider::start().await?;
        let mut config = config(&provider)?;
        if let Some(sso) = &mut config.sso {
            sso.settings = settings(&provider, &config.public_url.link(CALLBACK), scopes)?;
        }
        change(&mut config);
        // As the server does when it starts.
        let known = config.sso.as_ref().map(SsoConfig::provider);
        Db::from_pool(db.pool().clone())
            .settle_sso(known, config.password_sign_in)
            .await?;
        provider.allow_redirect(&config.public_url.link(CALLBACK));
        let state = AppState::new(Db::from_pool(db.pool().clone()), config);
        Ok(Self {
            root: Actor::create(db.pool(), "Root", InstanceRole::Admin).await?,
            ana: Actor::create(db.pool(), "Ana", InstanceRole::User).await?,
            app: App::with_state(state.clone()),
            state,
            who: Persona::new("ana"),
            provider,
            db,
        })
    }

    /// The next server on the same database, with other settings.
    pub(super) fn started_again(self, change: impl FnOnce(&mut Config)) -> Self {
        let mut config = self.state.config().clone();
        change(&mut config);
        let state = AppState::new(Db::from_pool(self.db.pool().clone()), config);
        Self {
            app: App::with_state(state.clone()),
            state,
            ..self
        }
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

/// Somebody's browser.
#[derive(Debug, Clone, Default)]
pub(super) struct Browser {
    pub(super) cookies: Cookies,
    /// The `Change-Key` of whatever it sends from now on.
    pub(super) key: Option<ChangeKey>,
}

impl Browser {
    pub(super) fn of(actor: &Actor) -> Self {
        Self {
            cookies: Cookies::from_header(&actor.cookie()),
            key: None,
        }
    }

    async fn send(
        &mut self,
        app: &App,
        method: Method,
        uri: &str,
        body: Option<Value>,
    ) -> Result<Answer> {
        let mut call = app.call(method, uri);
        if let Some(cookies) = self.cookies.header() {
            call = call.header(header::COOKIE, cookies);
        }
        if let Some(body) = body {
            call = call.json(body.to_string());
        }
        if let Some(key) = self.key {
            call = call.key(key);
        }
        let answer = call.send().await?;
        for line in answer.headers.get_all(header::SET_COOKIE) {
            self.cookies.keep(line.to_str()?)?;
        }
        Ok(answer)
    }

    pub(super) async fn get(&mut self, app: &App, uri: &str) -> Result<Answer> {
        self.send(app, Method::GET, uri, None).await
    }

    pub(super) async fn delete(&mut self, app: &App, uri: &str) -> Result<Answer> {
        self.send(app, Method::DELETE, uri, None).await
    }

    pub(super) async fn patch(&mut self, app: &App, uri: &str, body: Value) -> Result<Answer> {
        self.send(app, Method::PATCH, uri, Some(body)).await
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
        let names = self.cookies.kept.keys().map(String::as_str);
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
