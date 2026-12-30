//! An OpenID Connect provider for tests, on a free port of 127.0.0.1.
//!
//! It checks what a real one checks: the client's registration, the redirect address, PKCE, the
//! client secret, and that a code is used once. Its tokens look like authentik's. Told to
//! [misbehave](MockProvider::misbehave), it breaks one rule at a time.
//!
//! The client secret and the keys are made at start, except the RSA key, which is a published example.
//! So nothing secret is in the repository.

mod endpoints;
mod grants;
mod misbehaviour;
mod persona;
mod refresh;
mod rsa;
mod scim;
mod signer;
mod tokens;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context as _, Result, bail};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::grants::Grants;
use crate::refresh::Refreshes;
use crate::signer::Signer;

pub use misbehaviour::{Endpoint, Misbehaviour, Trouble};
pub use persona::Persona;
pub use scim::{LOST, Listing, Outgoing};
pub use signer::{KeyName, SignWith};
pub use tokens::Ended;

/// The id of the one registered client.
pub const CLIENT_ID: &str = "zettel-test";

/// How often each endpoint was asked, troubles included.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub discovery: u32,
    pub keys: u32,
    pub token: u32,
    pub userinfo: u32,
}

struct State {
    signer: Signer,
    redirect_uris: Vec<String>,
    grants: Grants,
    refreshes: Refreshes,
    misbehaviour: Vec<Misbehaviour>,
    counts: Counts,
    /// Whoever can log in over HTTP.
    people: Vec<Persona>,
    /// Everything confidential that passed through here.
    secrets: Vec<String>,
}

struct Shared {
    issuer: String,
    client_secret: String,
    state: Mutex<State>,
    /// Where a request that is [`Trouble::Held`] waits, until a test lets one through.
    door: Semaphore,
}

/// A running provider. Dropping it stops it.
pub struct MockProvider {
    shared: Arc<Shared>,
    _server: JoinSet<std::io::Result<()>>,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn discovery(&self) -> Value {
        let base = self.issuer.trim_end_matches('/');
        let mut document = json!({
            "issuer": self.issuer,
            "authorization_endpoint": format!("{base}/authorize/"),
            "token_endpoint": format!("{base}/token/"),
            "userinfo_endpoint": format!("{base}/userinfo/"),
            "jwks_uri": format!("{base}/jwks/"),
            "end_session_endpoint": format!("{base}/end-session/"),
            "backchannel_logout_supported": true,
            "backchannel_logout_session_supported": true,
            "response_types_supported": ["code"],
            "id_token_signing_alg_values_supported": ["RS256", "EdDSA", "ES256"],
            "token_endpoint_auth_methods_supported": ["client_secret_post", "client_secret_basic"],
            "code_challenge_methods_supported": ["plain", "S256"],
        });
        for how in &self.state().misbehaviour {
            if let Misbehaviour::Discovery(name, value) = how {
                document[name] = value.clone();
            }
        }
        document
    }

    /// See [`MockProvider::authorize`].
    fn authorize(&self, url: &str, who: &Persona) -> Result<String> {
        let endpoint = self.discovery()["authorization_endpoint"].clone();
        if !endpoint
            .as_str()
            .is_some_and(|start| url.starts_with(start))
        {
            bail!("this is not the address of the authorization endpoint");
        }
        let mut guard = self.state();
        let state = &mut *guard;
        if state.refreshes.is_deactivated(&who.subject) {
            bail!("invalid password");
        }
        let request = grants::Request::read(url, &state.redirect_uris)?;
        let code = signer::random_text()?;
        state.secrets.extend(request.secrets());
        state.secrets.push(code.clone());
        let mut back = request.callback(&code)?;
        for how in &state.misbehaviour {
            if let Misbehaviour::CallbackIssuer(issuer) = how {
                back.query_pairs_mut().append_pair("iss", issuer);
            }
        }
        state.secrets.push(back.to_string());
        state.grants.add(code, request, who.clone());
        Ok(back.to_string())
    }
}

impl MockProvider {
    /// Starts a provider that behaves.
    ///
    /// # Errors
    ///
    /// Fails without a free port or randomness.
    pub async fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .context("no free port")?;
        let address = listener.local_addr()?;
        // Characters that go wrong if a client does not encode them.
        let client_secret = format!("{} +/:%&=é", signer::random_text()?);
        let shared = Arc::new(Shared {
            door: Semaphore::new(0),
            issuer: format!("http://{address}/application/o/zettel/"),
            state: Mutex::new(State {
                signer: Signer::new()?,
                redirect_uris: Vec::new(),
                grants: Grants::default(),
                refreshes: Refreshes::default(),
                misbehaviour: Vec::new(),
                counts: Counts::default(),
                people: Vec::new(),
                secrets: vec![client_secret.clone()],
            }),
            client_secret,
        });
        let app = endpoints::router(Arc::clone(&shared));
        let mut server = JoinSet::new();
        server.spawn(async move { axum::serve(listener, app).await });
        Ok(Self {
            shared,
            _server: server,
        })
    }

    /// The issuer, with a final `/`, as authentik writes it.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.shared.issuer
    }

    /// The secret of [`CLIENT_ID`].
    #[must_use]
    pub fn client_secret(&self) -> &str {
        &self.shared.client_secret
    }

    /// Registers a redirect address of the client. Any other is refused, as is every address
    /// before the first was registered.
    pub fn allow_redirect(&self, uri: &str) {
        self.shared.state().redirect_uris.push(uri.to_owned());
    }

    /// Gives somebody an account. They can log in at the address of a sign-in over HTTP, by adding
    /// `login_hint` with their user name to it. Nobody is asked for a password. Somebody who has one is from now
    /// on as they are described here.
    pub fn welcome(&self, who: Persona) {
        let mut state = self.shared.state();
        state.people.retain(|other| other.subject != who.subject);
        state.people.push(who);
    }

    /// Everybody who has an account, with whether it is active: what a [`Listing`] is made of.
    #[must_use]
    pub fn everybody(&self) -> Vec<(Persona, bool)> {
        let state = self.shared.state();
        let everybody = state.people.iter().map(|who| {
            let is_active = !state.refreshes.is_deactivated(&who.subject);
            (who.clone(), is_active)
        });
        everybody.collect()
    }

    /// Does what a browser does with the address of a sign-in: logs in as `who`, and returns the
    /// address the provider sends the browser back to.
    ///
    /// # Errors
    ///
    /// Fails if a real provider would show its own error page instead.
    pub fn authorize(&self, url: &str, who: &Persona) -> Result<String> {
        self.shared.authorize(url, who)
    }

    /// The token this provider sends to the client's logout address when a session ends.
    ///
    /// # Errors
    ///
    /// Fails if signing does.
    pub fn logout_token(&self, ended: Ended<'_>) -> Result<String> {
        let mut state = self.shared.state();
        let claims = tokens::logout_claims(&self.shared.issuer, ended)?;
        self.shared.sign(&mut state, "logout+jwt", claims)
    }

    /// Breaks one more rule from now on.
    pub fn misbehave(&self, how: Misbehaviour) {
        self.shared.state().misbehaviour.push(how);
    }

    /// Lets one request go on that is [`Trouble::Held`], or the next one that will be.
    pub fn let_go(&self) {
        self.shared.door.add_permits(1);
    }

    /// Keeps all rules again.
    pub fn behave(&self) {
        self.shared.state().misbehaviour.clear();
    }

    /// Signs with another kind of key from now on. The key set always has one of each.
    pub fn sign_with(&self, kind: SignWith) {
        self.shared.state().signer.kind = kind;
    }

    /// Replaces the keys. The old ones leave the key set at once, as they do in authentik.
    ///
    /// # Errors
    ///
    /// Fails without randomness.
    pub fn replace_keys(&self, name: KeyName) -> Result<()> {
        self.shared.state().signer.replace(name)
    }

    #[must_use]
    pub fn requests(&self) -> Counts {
        self.shared.state().counts
    }

    /// Everything confidential that passed through so far: the client secret, `state`, `nonce`,
    /// codes, verifiers, callback addresses and tokens. For tests that search logs and errors.
    #[must_use]
    pub fn secrets(&self) -> Vec<String> {
        self.shared.state().secrets.clone()
    }
}

impl std::fmt::Debug for MockProvider {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MockProvider")
            .field("issuer", &self.shared.issuer)
            .finish_non_exhaustive()
    }
}
