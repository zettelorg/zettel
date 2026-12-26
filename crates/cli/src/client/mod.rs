//! Requests to one server, with the one credential that belongs to it.

mod call;
mod error;
mod patience;

use std::time::Duration;

use reqwest::header::{self, HeaderMap, HeaderValue};
use reqwest::{Method, RequestBuilder, StatusCode, Url, redirect};
use serde::Serialize;
use serde::de::{DeserializeOwned, IgnoredAny};
use zettel_api::ApiErrorCode;
use zettel_ops::{Answer, Catalog, Operation};

pub(crate) use self::call::{Call, GET_INFO, GET_SESSION};
use self::error::chain;
pub(crate) use self::error::{ClientError, Code, Refusal};
use self::patience::Patience;
use crate::credentials::Credential;
use crate::server::Server;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Between two pieces of an answer. The server gives up on a request sooner.
const READ_TIMEOUT: Duration = Duration::from_secs(60);
/// The largest answer that is kept in memory.
const MAX_ANSWER: usize = 64 * 1024 * 1024;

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

/// Name and value of what goes into the path or the query.
pub(crate) type Pairs<'a> = [(&'a str, &'a str)];

impl<'a> Client<'a> {
    /// Reads the certificates of this machine if the server is reached through TLS.
    pub(crate) fn new(
        server: Server,
        credential: Option<Credential>,
        catalog: &'a Catalog,
    ) -> Result<Self, ClientError> {
        zettel_tls::use_ring();
        let builder = reqwest::Client::builder()
            .user_agent(format!("ztl/{}", crate::VERSION))
            .connect_timeout(CONNECT_TIMEOUT)
            .read_timeout(READ_TIMEOUT)
            // A token must not follow to wherever somebody points.
            .redirect(redirect::Policy::none())
            .referer(false);
        // A proxy would get to read the token, which is not encrypted on this machine.
        let builder = if server.is_this_machine() {
            builder.no_proxy()
        } else {
            builder
        };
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

    /// Calls a route that the document describes. The answer is the JSON that the server sent, or
    /// nothing if the route has none.
    pub(crate) async fn call(
        &self,
        operation: &Operation,
        path: &Pairs<'_>,
        query: &Pairs<'_>,
        body: Option<String>,
    ) -> Result<Option<String>, ClientError> {
        let mut url = self.address(operation, path)?;
        if !query.is_empty() {
            url.query_pairs_mut().extend_pairs(query);
        }
        let method = method(operation);
        let reply = self.exchange(&Outgoing { method, url, body }).await?;
        match operation.answer {
            Answer::Nothing if reply.body.is_empty() => Ok(None),
            Answer::Nothing | Answer::Json(_) => self.json(&reply).map(Some),
            Answer::Bytes(_) | Answer::Socket | Answer::Redirect => Err(self.foreign(&reply)),
        }
    }

    /// Calls a route that a command written by hand needs.
    pub(crate) async fn send<B: Serialize, A: DeserializeOwned>(
        &self,
        call: &Call<B, A>,
        path: &Pairs<'_>,
        body: &B,
    ) -> Result<A, ClientError> {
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
        let answer = self.call(operation, path, &[], body).await?;
        serde_json::from_str(answer.as_deref().unwrap_or("null")).map_err(not_understood)
    }

    /// Sends one request, again if that can help, and judges the answer. Everything goes through here.
    pub(crate) async fn exchange(&self, outgoing: &Outgoing) -> Result<Reply, ClientError> {
        let mut patience = Patience::new(outgoing.method == Method::GET);
        loop {
            let (error, pause) = match self.once(outgoing).await {
                Ok(reply) if reply.status.is_success() => return Ok(reply),
                Ok(reply) => {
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

    async fn once(&self, outgoing: &Outgoing) -> Result<Reply, Failed> {
        let request = self.request(outgoing.method.clone(), outgoing.url.clone());
        let request = match &outgoing.body {
            Some(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.clone()),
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

    /// Asks a server that is too old how old it is.
    async fn with_version(&self, error: ClientError) -> ClientError {
        let ClientError::TooOld { refusal, .. } = error else {
            return error;
        };
        ClientError::TooOld {
            refusal,
            server_version: self.version().await,
        }
    }

    async fn version(&self) -> Option<String> {
        let operation = self.catalog.find(GET_INFO.id)?;
        let method = method(operation);
        let url = self.address(operation, &[]).ok()?;
        let body = None;
        let reply = self.once(&Outgoing { method, url, body }).await.ok()?;
        let info: zettel_api::Info = serde_json::from_slice(&reply.body).ok()?;
        Some(info.version)
    }

    /// The address of a route. A value is always one whole part of the path.
    fn address(&self, operation: &Operation, path: &Pairs<'_>) -> Result<Url, ClientError> {
        let mut url = self.server.url().clone();
        let parts = operation.path.as_str().trim_start_matches('/').split('/');
        let filled = parts.map(|part| {
            let Some(name) = part
                .strip_prefix('{')
                .and_then(|part| part.strip_suffix('}'))
            else {
                return Ok(part);
            };
            let value = path.iter().find(|(given, _)| *given == name);
            let value = value.map_or("", |(_, value)| value);
            // Whoever reads an address takes these for "stay here" and "go up", also percent-encoded.
            if matches!(value, "" | "." | "..") {
                return Err(ClientError::NoSegment(value.to_owned()));
            }
            Ok(value)
        });
        let filled = filled.collect::<Result<Vec<_>, _>>()?;
        if let Ok(mut segments) = url.path_segments_mut() {
            segments.clear().extend(filled);
        }
        Ok(url)
    }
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
        let lost = !error.is_connect() && !error.is_timeout() && !error.is_builder();
        let why = if error.is_timeout() {
            "it took too long".to_owned()
        } else {
            chain(error)
        };
        let address = address.to_owned();
        let error = ClientError::Unreachable { address, why };
        Self { error, lost }
    }
}

/// Sends a request once and reads the whole answer, whatever its status is.
pub(crate) async fn deliver(request: RequestBuilder, address: &str) -> Result<Reply, Failed> {
    let failed = |error| Failed::new(error, address);
    let mut response = request.send().await.map_err(failed)?;
    let status = response.status();
    let headers = std::mem::take(response.headers_mut());
    let mut body = Vec::new();
    while let Some(piece) = response.chunk().await.map_err(failed)? {
        if body.len() + piece.len() > MAX_ANSWER {
            let error = ClientError::TooLarge {
                address: address.to_owned(),
                limit: MAX_ANSWER,
            };
            return Err(Failed { error, lost: false });
        }
        body.extend_from_slice(&piece);
    }
    Ok(Reply {
        status,
        headers,
        body,
    })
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
