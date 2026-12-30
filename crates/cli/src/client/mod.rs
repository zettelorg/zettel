//! Requests to one server, with the one credential that belongs to it.

mod call;
mod error;
mod incoming;
mod patience;

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::time::Duration;

use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{ClientBuilder, Method, RequestBuilder, StatusCode, Url, redirect, retry};
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use zettel_api::{ApiErrorCode, CHANGE_KEY, ChangeKey};
use zettel_ops::{Answer, Catalog, Media, Operation};

pub(crate) use self::call::{
    Call, END_SESSION, GET_INFO, GET_PAGE, GET_SESSION, GET_TOKEN, START_SESSION,
};
use self::error::chain;
pub(crate) use self::error::{ClientError, Code, Refusal, Sent};
pub(crate) use self::incoming::Incoming;
use self::patience::Patience;
use crate::credentials::Credential;
use crate::path::{ApiPath, Segment};
use crate::server::Server;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Between two pieces of an answer. The server gives up on a request sooner.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// The largest answer that is kept in memory.
const MAX_ANSWER: usize = 64 * 1024 * 1024;
/// The same for an answer that says why there is none.
const MAX_REFUSAL: usize = 64 * 1024;

pub(crate) struct Client<'a> {
    http: reqwest::Client,
    server: Server,
    credential: Option<Credential>,
    catalog: &'a Catalog,
}

/// What a request is made of besides the credential. Without `Debug`: a password may be in the body.
pub(crate) struct Outgoing {
    pub(crate) method: Method,
    pub(crate) url: Url,
    /// JSON.
    pub(crate) body: Option<String>,
}

/// An answer. Without `Debug`: a new token may be in it.
pub(crate) struct Reply {
    pub(crate) status: StatusCode,
    pub(crate) headers: HeaderMap,
    pub(crate) body: Vec<u8>,
}

/// The values of the placeholders in a path.
pub(crate) type Places<'a> = [(&'a str, Segment)];

impl<'a> Client<'a> {
    /// Reads the certificates of this machine if the server is reached through TLS.
    pub(crate) fn new(
        server: Server,
        credential: Option<Credential>,
        catalog: &'a Catalog,
    ) -> Result<Self, ClientError> {
        zettel_tls::use_ring();
        let builder = builder(&server);
        let http = builder
            .build()
            .map_err(|error| ClientError::NoClient(chain(error)))?;
        Ok(Self {
            http,
            server,
            credential,
            catalog,
        })
    }

    /// The same server and somebody else.
    pub(crate) fn with(&self, credential: Credential) -> Self {
        Self {
            http: self.http.clone(),
            server: self.server.clone(),
            credential: Some(credential),
            catalog: self.catalog,
        }
    }

    pub(crate) fn server(&self) -> &Server {
        &self.server
    }

    /// Calls a route that the document describes. The answer is the JSON that the server sent, or
    /// nothing if the route has none, and the headers beside it.
    pub(crate) async fn call(
        &self,
        operation: &Operation,
        path: &Places<'_>,
        query: &[(&str, &str)],
        body: Option<String>,
    ) -> Result<(Option<String>, HeaderMap), ClientError> {
        let mut url = self.server.at(&ApiPath::of(&operation.path, path)?);
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let method = method(operation);
        let reply = self.exchange(&Outgoing { method, url, body }).await?;
        match operation.answer {
            Answer::Nothing if reply.body.is_empty() => Ok((None, reply.headers)),
            Answer::Nothing | Answer::Json(_) => Ok((Some(self.json(&reply)?), reply.headers)),
            Answer::Bytes(_) | Answer::Events(_) | Answer::Socket | Answer::Redirect => {
                Err(self.foreign(&reply))
            }
        }
    }

    /// Calls a route that a command written by hand needs.
    pub(crate) async fn send<B: Serialize, A: DeserializeOwned>(
        &self,
        call: &Call<B, A>,
        path: &Places<'_>,
        body: &B,
    ) -> Result<A, ClientError> {
        let (answer, _) = self.send_for_headers(call, path, body).await?;
        answer
    }

    /// The same with the headers of the answer, for what is only in a cookie. That is there and has to be
    /// looked after even if nobody understands the answer itself.
    pub(crate) async fn send_for_headers<B: Serialize, A: DeserializeOwned>(
        &self,
        call: &Call<B, A>,
        path: &Places<'_>,
        body: &B,
    ) -> Result<(Result<A, ClientError>, HeaderMap), ClientError> {
        let id = call.id;
        let not_understood = |error: serde_json::Error| ClientError::NotUnderstood {
            id,
            why: error.to_string(),
        };
        let operation = self.catalog.find(id).ok_or(ClientError::NoRoute(id))?;
        let body = match serde_json::to_string(body).map_err(not_understood)? {
            nothing if nothing == "null" => None,
            body => Some(body),
        };
        let (answer, headers) = self.call(operation, path, &[], body).await?;
        let answer = serde_json::from_str(answer.as_deref().unwrap_or("null"));
        Ok((answer.map_err(not_understood), headers))
    }

    /// Sends one request, again if that can help, and judges the answer. Everything with an answer that is
    /// read whole goes through here.
    ///
    /// A change has one key however often it is sent, so that nothing on the way can make it happen twice.
    pub(crate) async fn exchange(&self, outgoing: &Outgoing) -> Result<Reply, ClientError> {
        let only_reads = outgoing.method == Method::GET;
        let key = (!only_reads).then(ChangeKey::generate);
        let once = async || {
            let reply = self.once(outgoing, key).await?;
            Ok(if reply.status.is_success() {
                Ok(reply)
            } else {
                Err(reply)
            })
        };
        self.patiently(only_reads, once).await
    }

    /// Asks until there is an answer, as often as asking again can help. What `once` gives is the answer, or
    /// inside of it the one that refuses.
    async fn patiently<T>(
        &self,
        only_reads: bool,
        mut once: impl AsyncFnMut() -> Result<Result<T, Reply>, Failed>,
    ) -> Result<T, ClientError> {
        let mut patience = Patience::new(only_reads);
        loop {
            let (error, pause) = match once().await {
                Ok(Ok(answer)) => return Ok(answer),
                Ok(Err(reply)) => {
                    let pause = patience.after_answer(reply.status, &reply.headers);
                    (self.refused(&reply), pause)
                }
                Err(Failed { error, lost }) => {
                    (error, lost.then(|| patience.after_loss()).flatten())
                }
            };
            let Some(pause) = pause else {
                return Err(self.with_version(error).await);
            };
            tokio::time::sleep(pause).await;
        }
    }

    async fn once(&self, outgoing: &Outgoing, key: Option<ChangeKey>) -> Result<Reply, Failed> {
        let request = self.request(outgoing.method.clone(), outgoing.url.clone());
        let request = match &outgoing.body {
            Some(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.clone()),
            None => request,
        };
        let request = match key {
            Some(key) => named(request, key),
            None => request,
        };
        let request = request.header(header::ACCEPT, "application/json");
        deliver(request, &self.address_of_server()).await
    }

    /// A request with the credential. Without a token it says where it comes from, as a browser does:
    /// the server refuses a change by a cookie that does not.
    pub(crate) fn request(&self, method: Method, url: Url) -> RequestBuilder {
        let request = self.http.request(method, url);
        match &self.credential {
            Some(Credential::Token(token)) => request.header(
                header::AUTHORIZATION,
                secret(&format!("Bearer {}", token.expose())),
            ),
            Some(Credential::Session(session)) => request
                .header(header::COOKIE, secret(&session.cookie(&self.server)))
                .header(header::ORIGIN, self.server.origin()),
            None => request.header(header::ORIGIN, self.server.origin()),
        }
    }

    /// For messages.
    pub(crate) fn address_of_server(&self) -> String {
        self.server.to_string()
    }

    /// What an answer without success means.
    pub(crate) fn refused(&self, reply: &Reply) -> ClientError {
        let address = self.server.to_string();
        let status = reply.status;
        if status.is_redirection() {
            let to = reply.headers.get(header::LOCATION);
            let to = to.and_then(|to| self.server.url().join(to.to_str().ok()?).ok());
            // Only where, because the rest could be anything.
            let to = to.map_or_else(
                || "nowhere".to_owned(),
                |to| to.origin().ascii_serialization(),
            );
            return ClientError::Redirected {
                address,
                status,
                to,
            };
        }
        match Refusal::read(status, &reply.body).map(Box::new) {
            Some(refusal) => match refusal.code {
                Code::Known(ApiErrorCode::UnknownRoute | ApiErrorCode::MethodNotAllowed) => {
                    ClientError::TooOld {
                        refusal,
                        server_version: None,
                    }
                }
                Code::Known(_) | Code::Unknown(_) => ClientError::Refused(refusal),
            },
            None => self.foreign(reply),
        }
    }

    fn foreign(&self, reply: &Reply) -> ClientError {
        let kind = reply.headers.get(header::CONTENT_TYPE);
        let kind = kind.and_then(|kind| kind.to_str().ok());
        let what = match kind {
            _ if reply.body.is_empty() => "nothing",
            Some(kind) => kind.split(';').next().unwrap_or(kind),
            None => "of an unknown kind",
        };
        ClientError::Foreign {
            address: self.server.to_string(),
            status: reply.status,
            what: what.to_owned(),
        }
    }

    /// The JSON in an answer. A page that a proxy sends with a 200 is no success.
    pub(crate) fn json(&self, reply: &Reply) -> Result<String, ClientError> {
        let text = std::str::from_utf8(&reply.body);
        let text = text
            .ok()
            .filter(|text| serde_json::from_str::<IgnoredAny>(text).is_ok());
        text.map(str::to_owned).ok_or_else(|| self.foreign(reply))
    }

    /// What is in an answer that is not JSON. Only a file has this type: anything else comes from a proxy
    /// or from another site.
    pub(crate) fn file<'r>(&self, reply: &'r Reply) -> Result<&'r [u8], ClientError> {
        let kind = reply.headers.get(header::CONTENT_TYPE);
        if kind.is_some_and(|kind| kind == Media::File.to_string().as_str()) {
            return Ok(&reply.body);
        }
        Err(self.foreign(reply))
    }

    /// Asks a server that lacks a route, or did not take what this version sends, which version it is.
    async fn with_version(&self, error: ClientError) -> ClientError {
        if let ClientError::TooOld { refusal, .. } = error {
            return ClientError::TooOld {
                refusal,
                server_version: self.version().await,
            };
        }
        let ClientError::Refused(refusal) = error else {
            return error;
        };
        if refusal.code != Code::Known(ApiErrorCode::BadRequest) {
            return ClientError::Refused(refusal);
        }
        match self.version().await {
            Some(server_version) if server_version != crate::VERSION => ClientError::OtherVersion {
                refusal,
                server_version,
            },
            Some(_) | None => ClientError::Refused(refusal),
        }
    }

    async fn version(&self) -> Option<String> {
        let operation = self.catalog.find(GET_INFO.id)?;
        let method = method(operation);
        let url = self.server.at(&ApiPath::of(&operation.path, &[]).ok()?);
        let body = None;
        let outgoing = Outgoing { method, url, body };
        let reply = self.once(&outgoing, None).await.ok()?;
        let info: AnyInfo = serde_json::from_slice(&reply.body).ok()?;
        Some(info.version)
    }
}

/// What every server has ever said about itself. An older one does not know the rest of what this version does.
#[derive(Deserialize)]
struct AnyInfo {
    version: String,
}

fn builder(server: &Server) -> ClientBuilder {
    let builder = reqwest::Client::builder()
        .user_agent(format!("ztl/{}", crate::VERSION))
        .connect_timeout(CONNECT_TIMEOUT)
        .read_timeout(READ_TIMEOUT)
        // Only `Patience` repeats a request, and never one that changes something. The library repeats what it
        // could not begin to send on a connection that was kept, and what the server refused in HTTP/2. That
        // is safe as long as it is right about both. Without connections that are kept there is no such case.
        .retry(retry::never())
        .pool_max_idle_per_host(0)
        // A token must not follow to wherever somebody points.
        .redirect(redirect::Policy::none())
        .referer(false);
    if !server.is_this_machine() {
        return builder;
    }
    // The token is not encrypted on this machine. A proxy would get to read it, and so would another
    // machine that the network calls `localhost`.
    let here = [
        SocketAddr::from((Ipv4Addr::LOCALHOST, 0)),
        SocketAddr::from((Ipv6Addr::LOCALHOST, 0)),
    ];
    builder.no_proxy().resolve_to_addrs("localhost", &here)
}

/// The request for a change, with the key that the server knows it by.
pub(crate) fn named(request: RequestBuilder, key: ChangeKey) -> RequestBuilder {
    request.header(CHANGE_KEY, key.0.to_string())
}

/// A request without a complete answer.
#[derive(Debug)]
pub(crate) struct Failed {
    pub(crate) error: ClientError,
    /// Whether the connection was there and broke, so that trying again can help.
    lost: bool,
}

impl From<Failed> for ClientError {
    fn from(failed: Failed) -> Self {
        failed.error
    }
}

impl Failed {
    fn new(error: reqwest::Error, address: &str) -> Self {
        let error_is_early = error.is_connect() || error.is_builder();
        let lost = !error_is_early && !error.is_timeout();
        let why = if error.is_timeout() {
            "it took too long".to_owned()
        } else {
            chain(error)
        };
        let sent = if error_is_early {
            Sent::Nothing
        } else {
            Sent::Perhaps
        };
        let address = address.to_owned();
        let error = ClientError::Unreachable { address, why, sent };
        Self { error, lost }
    }
}

/// Sends a request once and reads the whole answer, whatever its status is.
pub(crate) async fn deliver(request: RequestBuilder, address: &str) -> Result<Reply, Failed> {
    Incoming::of(request, address).await?.whole().await
}

fn method(operation: &Operation) -> Method {
    match operation.method {
        zettel_ops::Method::Get => Method::GET,
        zettel_ops::Method::Put => Method::PUT,
        zettel_ops::Method::Post => Method::POST,
        zettel_ops::Method::Patch => Method::PATCH,
        zettel_ops::Method::Delete => Method::DELETE,
    }
}

/// A header that no `Debug` output shows. Both kinds of secret are plain ASCII, so this never fails.
fn secret(value: &str) -> HeaderValue {
    let mut value = HeaderValue::from_str(value).unwrap_or(HeaderValue::from_static(""));
    value.set_sensitive(true);
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn localhost_is_this_machine_whatever_the_network_says() {
        zettel_tls::use_ring();
        let shown = |address| format!("{:?}", builder(&Server::parse(address).unwrap()));
        for here in ["http://localhost:1", "https://localhost"] {
            let shown = shown(here);
            assert!(shown.contains("127.0.0.1:0, [::1]:0"), "{shown}");
        }
        assert!(!shown("https://notes.example.org").contains("127.0.0.1"));
    }

    #[test]
    fn no_debug_output_shows_a_credential() {
        assert_eq!(format!("{:?}", secret("Bearer x")), "Sensitive");
    }
}
