use std::fmt;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use tokio::sync::OnceCell;
use tokio::task::spawn_blocking;
use tokio::time::{Instant, timeout};
use url::Url;

use crate::Error;
use crate::address::Reach;
use crate::attempt::{AttemptSecret, Returned};
use crate::cache::{Cache, Need, Seen};
use crate::http::{Http, fetch, is_there, send};
use crate::id_token::IdToken;
use crate::jwt::{NotSigned, Unverified, Verified};
use crate::keys::{Key, read_keys};
use crate::login::{FreshLogin, Login, MaxAge};
use crate::logout::{Logout, LogoutToken};
use crate::metadata::{Metadata, check_callback_issuer};
use crate::object::Object;
use crate::person::Person;
use crate::redemption::{Grant, GrantedScopes, Tokens, request};
use crate::refresh::{RefreshToken, usable};
use crate::settings::Settings;
use crate::token::{CLOCK_SKEW, Expected, Kind, Now, read};

/// For everything one call does together, however many requests it takes. Each request has a
/// shorter limit of its own.
const DEADLINE: Duration = Duration::from_secs(20);

/// What was read from the provider: its discovery document and its keys.
pub(crate) struct Provider {
    pub(crate) metadata: Metadata,
    keys: Vec<Key>,
}

/// Talks to one provider.
///
/// Nothing is fetched before it is needed, so a provider that is down does not keep the server from
/// starting. Share one client: it holds the provider's keys and limits how often they are read.
pub struct Client {
    pub(crate) settings: Arc<Settings>,
    http: Arc<OnceCell<Http>>,
    cache: Cache<Provider>,
    /// Whether anything answers for the provider. See [`Client::authorization`].
    presence: Cache<()>,
}

/// Where to send the browser, and what to remember.
#[derive(Clone)]
#[non_exhaustive]
pub struct Authorization {
    /// Contains `state` and `nonce`: keep it out of logs.
    pub url: Url,
    /// Comes back in the callback. Store its hash, and let it work once.
    pub state: String,
}

/// A sign-in the provider has confirmed.
#[derive(Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct SignIn<L: Login> {
    pub person: Person,
    pub scopes: GrantedScopes,
    /// When the person last logged in at the provider, for a [`FreshLogin`]. Nothing for an
    /// [`crate::AnyLogin`], where nobody asked.
    pub logged_in_at: L::Time,
    /// For asking about the person again without them, if [`Settings::asks_to_ask_again`] and the provider agreed.
    pub refresh: Option<RefreshToken>,
}

impl SignIn<FreshLogin> {
    /// Whether the person logged in for the attempt that began at `began`, by this server's clock:
    /// at most `max_age` before it, which is what the provider was asked for, and [`CLOCK_SKEW`].
    #[must_use]
    pub fn is_fresh(&self, began: SystemTime, max_age: MaxAge) -> bool {
        let earliest = began.checked_sub(max_age.as_duration() + CLOCK_SKEW);
        earliest.is_some_and(|earliest| self.logged_in_at >= earliest)
    }
}

impl Client {
    #[must_use]
    pub fn new(settings: Settings) -> Self {
        Self {
            settings: Arc::new(settings),
            http: Arc::default(),
            cache: Cache::new(),
            presence: Cache::new(),
        }
    }

    /// Asks the provider right now, for an admin who wants to know whether it works.
    ///
    /// # Errors
    ///
    /// Whatever would also keep people from signing in. A failure is believed for ten seconds.
    pub async fn check(&self) -> Result<(), Error> {
        let need = Need::Since(Instant::now());
        within_deadline(self.provider(need)).await.map(drop)
    }

    /// Where to send the browser for a new attempt.
    ///
    /// What is known from before would be enough for that. But if the provider is away, the browser
    /// would end on an error page that leads nowhere. So this asks whether it is there, at most every
    /// ten seconds.
    ///
    /// # Errors
    ///
    /// Fails if the provider cannot be reached or is set up wrongly.
    pub async fn authorization<L: Login>(
        &self,
        attempt: &AttemptSecret,
        login: L,
    ) -> Result<Authorization, Error> {
        let provider = within_deadline(async {
            let provider = self.provider(Need::Fresh).await?;
            if !provider.is_recent() {
                self.require_presence().await?;
            }
            Ok(provider)
        });
        let provider = provider.await?;
        let mut url = provider.value.metadata.authorization_endpoint.clone();
        let state = attempt.state::<L>();
        let max_age = login.max_age();
        let max_age = max_age.map(|age| age.as_duration().as_secs().to_string());
        url.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &self.settings.client_id)
            .append_pair("redirect_uri", &self.settings.redirect_uri)
            .append_pair("scope", &self.settings.scopes)
            .append_pair("state", &state)
            .append_pair("nonce", &attempt.nonce())
            .append_pair("code_challenge", &attempt.challenge())
            .append_pair("code_challenge_method", "S256")
            .extend_pairs(max_age.map(|age| ("max_age", age)));
        Ok(Authorization { url, state })
    }

    /// Trades the code of a callback for the person who signed in. `issuer` is the callback's `iss`
    /// parameter. The provider is asked once, so this cannot be repeated with the same code.
    ///
    /// # Errors
    ///
    /// Fails if the provider refuses, cannot be reached, takes longer than 20 seconds for all of
    /// it, or sends a token that does not hold.
    pub async fn redeem<L: Login>(
        &self,
        returned: Returned<'_, L>,
        code: &str,
        issuer: Option<&str>,
    ) -> Result<SignIn<L>, Error> {
        within_deadline(self.redeem_slowly(&returned, code, issuer)).await
    }

    async fn redeem_slowly<L: Login>(
        &self,
        returned: &Returned<'_, L>,
        code: &str,
        issuer: Option<&str>,
    ) -> Result<SignIn<L>, Error> {
        let provider = self.provider(Need::Fresh).await?.value;
        let metadata = &provider.metadata;
        check_callback_issuer(issuer, metadata.callback_issuer, &self.settings.issuer)?;
        let post = self.http().await?.post(&metadata.token_endpoint);
        let verifier = &*returned.verifier();
        let grant = Grant::Code { code, verifier };
        let request = request(post, &self.settings, metadata.secret_in, grant);
        let tokens = Tokens::read(&send(request).await?)?;
        let (person, logged_in_at) = self.token(&tokens.id_token, &IdToken(returned)).await?;
        Ok(SignIn {
            person: self.completed(person, metadata, &tokens).await?,
            refresh: usable(&tokens, &self.settings),
            scopes: tokens.scopes,
            logged_in_at,
        })
    }

    /// Asks the userinfo endpoint, if there is one and the ID token left something important out.
    pub(crate) async fn completed(
        &self,
        person: Person,
        metadata: &Metadata,
        tokens: &Tokens,
    ) -> Result<Person, Error> {
        let Some(url) = &metadata.userinfo_endpoint else {
            return Ok(person);
        };
        if !person.profile.is_incomplete() {
            return Ok(person);
        }
        let Some(bearer) = tokens.bearer()? else {
            return Ok(person);
        };
        let body = fetch(self.http().await?.get(url).bearer_auth(bearer)).await?;
        person.completed_by(&Object::read("its userinfo", &body)?)
    }

    /// Reads a back-channel logout token.
    ///
    /// # Errors
    ///
    /// [`Error::Invalid`] if the token does not hold. [`Error::Unavailable`] if that cannot be
    /// decided now, because the keys cannot be read or were read a moment ago and do not have the
    /// one it names. The provider should send it again then.
    pub async fn logout(&self, token: &str) -> Result<Logout, Error> {
        within_deadline(self.token(token, &LogoutToken)).await
    }

    /// The page where a browser ends its session at the provider, if the provider was reached before
    /// and has one. Never waits. It offers no way back to this server.
    #[must_use]
    pub fn sign_out_url(&self) -> Option<Url> {
        let mut url = self.cache.last()?.metadata.end_session_endpoint.clone()?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.settings.client_id);
        Some(url)
    }

    /// The one way from a token's text to its content, for every kind.
    pub(crate) async fn token<K: Kind>(&self, text: &str, kind: &K) -> Result<K::Content, Error> {
        let token = Unverified::parse(text)?;
        let verified = self.verified(&token).await?;
        let expected = Expected {
            issuer: &self.settings.issuer,
            client_id: &self.settings.client_id,
            other_audiences: &self.settings.other_audiences,
            now: Now::from_system()?,
        };
        read(&verified, kind, expected)
    }

    /// Checks the signature. If it does not fit the known keys, the provider may have new ones,
    /// perhaps under the old name. So they are read again, at most every ten seconds whatever arrives.
    async fn verified(&self, token: &Unverified<'_>) -> Result<Verified, Error> {
        let arrived = Instant::now();
        let known = self.provider(Need::Fresh).await?;
        if let Ok(verified) = token.verify(&known.value.keys) {
            return Ok(verified);
        }
        let renewed = self.provider(Need::Renewed).await?;
        token.verify(&renewed.value.keys).map_err(|why| match why {
            NotSigned::WrongSignature => Error::invalid("a token has a wrong signature"),
            NotSigned::UnknownKey if renewed.began >= arrived => {
                Error::invalid("a token is signed with an unknown key")
            }
            NotSigned::UnknownKey => Error::unavailable(
                "a token is signed with an unknown key, and the keys were read a moment ago",
            ),
        })
    }

    /// What the provider says about itself. Whatever goes wrong here, it could not be read: that is
    /// a reason to try again, and never the fault of a token that waits to be judged.
    pub(crate) async fn provider(&self, need: Need) -> Result<Seen<Provider>, Error> {
        let read = || read_provider(Arc::clone(&self.http), Arc::clone(&self.settings));
        self.cache.get(need, read).await.map_err(Error::for_now)
    }

    /// Fails if nothing answers for the provider, or only a proxy that says so. A document that is
    /// there but wrong is no reason, nor are keys that cannot be read: people still get in with what
    /// is known.
    pub(crate) async fn require_presence(&self) -> Result<(), Error> {
        let read = || {
            let (made, settings) = (Arc::clone(&self.http), Arc::clone(&self.settings));
            async move {
                let http = http(&made, settings.reach).await?;
                is_there(http.get(&settings.discovery)).await
            }
        };
        let seen = self.presence.get(Need::Renewed, read).await;
        seen.map(drop).map_err(Error::for_now)
    }

    pub(crate) async fn http(&self) -> Result<&Http, Error> {
        http(&self.http, self.settings.reach).await
    }
}

/// The HTTP client, made at first use: it needs the system's certificates, and a server without any
/// should still start. Only one that works is kept.
async fn http(made: &OnceCell<Http>, reach: Reach) -> Result<&Http, Error> {
    let make = || async move {
        let http = spawn_blocking(move || Http::new(reach)).await;
        let interrupted = |_| Error::unavailable("reading the certificates was interrupted");
        http.map_err(interrupted)?.map_err(|error| {
            let why = "no HTTPS connection is possible: check the CA certificates of this system, or \
                       the file that SSL_CERT_FILE names";
            tracing::error!(%error, "{why}");
            Error::Unavailable(format!("{why} ({error})"))
        })
    };
    made.get_or_try_init(make).await
}

async fn read_provider(
    made: Arc<OnceCell<Http>>,
    settings: Arc<Settings>,
) -> Result<Provider, Error> {
    let http = http(&made, settings.reach).await?;
    let document = fetch(http.get(&settings.discovery)).await?;
    let metadata = Metadata::read(&document, &settings.issuer, settings.reach)?;
    let keys = read_keys(&fetch(http.get(&metadata.jwks_uri)).await?)?;
    Ok(Provider { metadata, keys })
}

async fn within_deadline<T>(work: impl Future<Output = Result<T, Error>>) -> Result<T, Error> {
    within(DEADLINE, work).await
}

pub(crate) async fn within<T>(
    limit: Duration,
    work: impl Future<Output = Result<T, Error>>,
) -> Result<T, Error> {
    match timeout(limit, work).await {
        Ok(result) => result,
        Err(_) => {
            let seconds = limit.as_secs();
            Err(Error::unavailable(format!(
                "it took more than {seconds} seconds"
            )))
        }
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Client").field(&self.settings).finish()
    }
}

impl fmt::Debug for Authorization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Authorization(..)")
    }
}

impl<L: Login> fmt::Debug for SignIn<L> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SignIn")
            .field("scopes", &self.scopes)
            .finish_non_exhaustive()
    }
}
