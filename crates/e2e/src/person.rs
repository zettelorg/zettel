//! Somebody who talks to the server over HTTP, as the web page or a program does.

use std::sync::{LazyLock, Mutex, PoisonError};

use anyhow::{Context as _, Result, anyhow, bail};
use reqwest::header::{COOKIE, SET_COOKIE};
use reqwest::{Method, Response, Url};
use serde::Serialize;
use serde::de::DeserializeOwned;
use zettel_api::{ApiErrorBody, ApiErrorCode, CHANGE_KEY, ChangeKey, SessionId, WorkspaceId};
use zettel_ops::{Catalog, Method as Asks, Operation};
use zettel_test_support::Cookies;
use zettel_test_support::fixtures::Actor;

use crate::Member;

/// The document that everybody who calls the server goes by.
static CATALOG: LazyLock<Result<Catalog>> = LazyLock::new(|| {
    let document = include_str!("../../../api/openapi.json");
    let document = serde_json::from_str(document).context("reading api/openapi.json")?;
    Catalog::read(&document).map_err(|problems| anyhow!("{problems}"))
});

fn operation(id: &str) -> Result<&'static Operation> {
    let catalog = CATALOG.as_ref().map_err(|error| anyhow!("{error:#}"))?;
    catalog.find(id).with_context(|| format!("no route {id}"))
}

/// Why there is no result.
#[derive(Debug, thiserror::Error)]
pub enum CallError {
    #[error("refused: {0:?}")]
    Refused(ApiErrorBody),
    /// Nobody was there, so nothing was done.
    #[error("nobody is there")]
    Unreachable(#[source] reqwest::Error),
    /// There was no answer, or only half of one. Nobody knows whether anything was done.
    #[error("no answer")]
    Lost(#[source] anyhow::Error),
    /// An answer that this server never gives, or a call that cannot be made.
    #[error(transparent)]
    Wrong(#[from] anyhow::Error),
}

impl From<reqwest::Error> for CallError {
    fn from(error: reqwest::Error) -> Self {
        if error.is_connect() {
            return Self::Unreachable(error);
        }
        Self::Lost(error.into())
    }
}

/// Who they are to the server.
#[derive(Debug)]
enum Credential {
    /// Whatever the server gave the browser to remember.
    Cookies(Mutex<Cookies>),
    /// The secret of an API token.
    Token(String),
}

/// Which of their changes somebody names with a [`ChangeKey`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Names {
    /// The ones that a test gives a key itself.
    OnlyGiven,
    /// Each one, with a new key, as the web page does.
    EachChange,
}

/// Somebody at a browser, or a program with a token.
#[derive(Debug)]
pub struct Person {
    server: String,
    http: reqwest::Client,
    credential: Credential,
    names: Names,
}

impl Person {
    fn new(server: String, credential: Credential) -> Result<Self> {
        zettel_tls::use_ring();
        // An answer that says to go somewhere else is an answer too.
        let http = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none());
        Ok(Self {
            server,
            http: http.build()?,
            credential,
            names: Names::OnlyGiven,
        })
    }

    /// From now on each change that they ask for has a name of its own, as those of the web page have. The
    /// transaction of a named change stores the name first, with the id of whoever asks.
    pub fn name_changes(&mut self) {
        self.names = Names::EachChange;
    }

    fn at_browser(server: String, cookies: Cookies) -> Result<Self> {
        Self::new(server, Credential::Cookies(Mutex::new(cookies)))
    }

    /// Somebody who has never been to the server at this address.
    ///
    /// # Errors
    ///
    /// Fails if there can be no HTTP client.
    pub fn stranger(server: impl Into<String>) -> Result<Self> {
        Self::at_browser(server.into(), Cookies::default())
    }

    /// Somebody who has signed in.
    ///
    /// # Errors
    ///
    /// Fails if there can be no HTTP client.
    pub fn signed_in(server: impl Into<String>, actor: &Actor) -> Result<Self> {
        Self::at_browser(server.into(), Cookies::from_header(&actor.cookie()))
    }

    /// A program with an API token.
    ///
    /// # Errors
    ///
    /// Fails if there can be no HTTP client.
    pub fn program(server: impl Into<String>, secret: &str) -> Result<Self> {
        Self::new(server.into(), Credential::Token(secret.to_owned()))
    }

    /// The same person in one of their workspaces.
    #[must_use]
    pub fn member_of(self, workspace: WorkspaceId) -> Member {
        Member::new(self, workspace)
    }

    #[must_use]
    pub fn server(&self) -> &str {
        &self.server
    }

    /// The header that says who this is.
    #[must_use]
    pub fn credential(&self) -> Option<(&'static str, String)> {
        match &self.credential {
            Credential::Cookies(cookies) => {
                let cookies = cookies.lock().unwrap_or_else(PoisonError::into_inner);
                Some((COOKIE.as_str(), cookies.header()?))
            }
            Credential::Token(secret) => Some(("authorization", format!("Bearer {secret}"))),
        }
    }

    /// The route with this operation id. `path` has what goes in the braces of its address, in their order.
    #[must_use]
    pub fn call(&self, operation: &'static str, path: &[&dyn Segment]) -> Call<'_> {
        Call {
            person: self,
            operation,
            path: path.iter().map(|part| part.segment()).collect(),
            query: Vec::new(),
            headers: Vec::new(),
            body: Ok(Body::None),
        }
    }

    fn remember(&self, answer: &Response) -> Result<()> {
        let Credential::Cookies(cookies) = &self.credential else {
            return Ok(());
        };
        let mut cookies = cookies.lock().unwrap_or_else(PoisonError::into_inner);
        for line in answer.headers().get_all(SET_COOKIE) {
            cookies.keep(line.to_str()?)?;
        }
        Ok(())
    }

    /// Goes to an address, as a browser does that is sent there, and returns where that sends it.
    ///
    /// # Errors
    ///
    /// Fails if it sends nobody anywhere.
    pub async fn follow(&self, address: &str) -> Result<String> {
        let mut request = self.http.get(address);
        if address.starts_with(&self.server)
            && let Some((name, value)) = self.credential()
        {
            request = request.header(name, value);
        }
        let answer = request.send().await?;
        let next = answer.headers().get(reqwest::header::LOCATION);
        let next = next.with_context(|| format!("{} from {address}", answer.status()))?;
        let next = next.to_str()?.to_owned();
        if address.starts_with(&self.server) {
            self.remember(&answer)?;
        }
        Ok(next)
    }
}

/// Something that stands in an address.
pub trait Segment: std::fmt::Debug + Sync {
    fn segment(&self) -> String;
}

/// A word, such as the name of a provider.
impl Segment for &'static str {
    fn segment(&self) -> String {
        (*self).to_owned()
    }
}

macro_rules! ids {
    ($($id:ty),*) => {
        $(impl Segment for $id {
            fn segment(&self) -> String {
                self.0.to_string()
            }
        })*
    };
}
ids!(
    WorkspaceId,
    SessionId,
    zettel_api::AccessListId,
    zettel_api::AiConnectionId,
    zettel_api::AiConversationId,
    zettel_api::AiTurnId,
    zettel_api::TextHelpId,
    zettel_api::ApiTokenId,
    zettel_api::FileId,
    zettel_api::GroupId,
    zettel_api::ImportId,
    zettel_api::OptionId,
    zettel_api::PageId,
    zettel_api::PropertyId,
    zettel_api::PublicLinkId,
    zettel_api::SpaceId,
    zettel_api::VersionId,
    zettel_api::TagId,
    zettel_api::ThreadId,
    zettel_api::UserId,
    zettel_api::ViewId
);

/// What a visitor has.
impl Segment for zettel_api::PublicLinkSecret {
    fn segment(&self) -> String {
        self.expose().to_owned()
    }
}

/// What goes along with a request.
#[derive(Debug)]
enum Body {
    None,
    Json(serde_json::Value),
    File(Vec<u8>),
}

/// A request that is about to be sent.
#[derive(Debug)]
pub struct Call<'a> {
    person: &'a Person,
    operation: &'static str,
    path: Vec<String>,
    query: Vec<(&'static str, String)>,
    headers: Vec<(&'static str, String)>,
    body: Result<Body, serde_json::Error>,
}

impl Call<'_> {
    #[must_use]
    pub fn body(mut self, body: &impl Serialize) -> Self {
        self.body = serde_json::to_value(body).map(Body::Json);
        self
    }

    /// The bytes of a file.
    #[must_use]
    pub fn file(mut self, bytes: Vec<u8>) -> Self {
        self.body = Ok(Body::File(bytes));
        self
    }

    #[must_use]
    pub fn query(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.query.push((name, value.into()));
        self
    }

    /// Something that a proxy adds, for example.
    #[must_use]
    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    /// Names the change that this asks for, as the web page does.
    #[must_use]
    pub fn key(self, key: ChangeKey) -> Self {
        self.header(CHANGE_KEY, key.0.to_string())
    }

    /// Sends it, and reads the answer.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn get<T: DeserializeOwned>(self) -> Result<T, CallError> {
        let answer = self.send().await?;
        let body = answer.bytes().await.map_err(CallError::from)?;
        let read = serde_json::from_slice(&body);
        Ok(read.with_context(|| format!("{}", String::from_utf8_lossy(&body)))?)
    }

    /// Sends it, and reads a file.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered to the end.
    pub async fn bytes(self) -> Result<Vec<u8>, CallError> {
        let answer = self.send().await?;
        let body = answer.bytes().await.map_err(CallError::from)?;
        Ok(body.to_vec())
    }

    /// Sends it. The answer has nothing in it.
    ///
    /// # Errors
    ///
    /// Fails if it is refused, or not answered.
    pub async fn done(self) -> Result<(), CallError> {
        let answer = self.send().await?;
        let body = answer.bytes().await.map_err(CallError::from)?;
        if body.is_empty() {
            return Ok(());
        }
        Err(anyhow!("it says {}", String::from_utf8_lossy(&body)).into())
    }

    fn address(&self, operation: &Operation) -> Result<Url> {
        let mut address = operation.path.to_string();
        let mut parts = self.path.iter();
        for name in operation.path.placeholders() {
            let part = parts.next().with_context(|| format!("no {name}"))?;
            address = address.replacen(&format!("{{{name}}}"), part, 1);
        }
        if parts.next().is_some() {
            bail!("{} has fewer parts than {:?}", operation.path, self.path);
        }
        let mut url = Url::parse(&format!("{}{address}", self.person.server))?;
        if !self.query.is_empty() {
            url.query_pairs_mut().extend_pairs(&self.query);
        }
        Ok(url)
    }

    /// A name for the change that this asks for, if they name each one and a test has not named this one.
    fn name(&self, operation: &Operation) -> Option<(&'static str, String)> {
        let is_named = self.headers.iter().any(|(name, _)| *name == CHANGE_KEY);
        let names = self.person.names == Names::EachChange && operation.method != Asks::Get;
        (names && !is_named).then(|| (CHANGE_KEY, ChangeKey::generate().0.to_string()))
    }

    async fn send(self) -> Result<Response, CallError> {
        let operation = operation(self.operation)?;
        let address = self.address(operation)?;
        let method = Method::from_bytes(operation.method.to_string().as_bytes());
        let mut request = self
            .person
            .http
            .request(method.context("a method")?, address)
            // What a browser says about a page of this server.
            .header("sec-fetch-site", "same-origin");
        let said = self.headers.iter().cloned();
        let said = said.chain(self.person.credential());
        for (name, value) in said.chain(self.name(operation)) {
            request = request.header(name, value);
        }
        request = match self.body.context("writing the request")? {
            Body::None => request,
            Body::Json(body) => request.json(&body),
            Body::File(bytes) => request
                .header("content-type", "application/octet-stream")
                .body(bytes),
        };
        let answer = request.send().await.map_err(CallError::from)?;
        self.person.remember(&answer)?;
        let status = answer.status();
        if status.as_u16() == operation.status {
            return Ok(answer);
        }
        let body = answer.bytes().await.map_err(CallError::from)?;
        let read = serde_json::from_slice(&body);
        let what = || format!("{status}: {}", String::from_utf8_lossy(&body));
        let body = read.with_context(what)?;
        Err(CallError::Refused(body))
    }
}

/// Why something was refused. It has to be.
///
/// # Errors
///
/// Fails if it was done, or there was no answer.
pub fn refused<T: std::fmt::Debug>(answer: Result<T, CallError>) -> Result<ApiErrorCode> {
    match answer {
        Ok(done) => bail!("it was not refused: {done:?}"),
        Err(CallError::Refused(body)) => Ok(body.code),
        Err(other @ (CallError::Unreachable(_) | CallError::Lost(_) | CallError::Wrong(_))) => {
            Err(other.into())
        }
    }
}
