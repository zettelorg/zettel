//! Requests to the API, inside the process. They go through the whole router, so whatever it checks for a
//! request from outside, it checks for these.

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode, header};
use axum::response::Response;
use serde::de::DeserializeOwned;
use tokio_util::sync::CancellationToken;
use tower::ServiceExt as _;
use zettel_api::{CHANGE_KEY, ChangeKey};

use crate::Caller;
use crate::failure::Failure;
use crate::input::{Call, Sent};
use crate::repeat::{Then, Tries};
use crate::reply::Reply;
use crate::tool_call::ToolCall;

/// The most that an answer may have, in bytes. Nothing the API sends as JSON comes near it.
const ANSWER_LIMIT: usize = 64 * 1024 * 1024;

const FORWARDED_FOR: HeaderName = HeaderName::from_static("x-forwarded-for");

/// The API as one caller sees it.
#[derive(Debug)]
pub struct Api<'a> {
    /// The whole application, with everything around it.
    pub router: &'a Router,
    pub caller: &'a Caller,
    /// The request that brought the call. It says where the caller is.
    pub outer: &'a Parts,
    /// Cancelled when the server stops. Then no change is sent again.
    pub stopping: &'a CancellationToken,
}

impl Api<'_> {
    /// What a route answers that only reads, for a client.
    pub(crate) async fn read(&self, call: &Call, by: &ToolCall) -> Result<Reply, Failure> {
        self.ask(call, by, None).await
    }

    /// The same as a value, for this crate. Not for the text of a page or a list, which can be long, unless the route says how
    /// long that can be, as the one for the tree does.
    pub(crate) async fn get<T: DeserializeOwned>(
        &self,
        call: &Call,
        by: &ToolCall,
    ) -> Result<T, Failure> {
        let (_, json) = self.bytes(call, by, None).await?;
        serde_json::from_slice(&json).map_err(|error| {
            tracing::error!(%error, "a route does not answer with its type");
            Failure::internal()
        })
    }

    /// The same for one that changes something. The change is made once, however often it has to be sent: see
    /// `repeat.rs`.
    pub(crate) async fn change(&self, call: &Call, by: &ToolCall) -> Result<Reply, Failure> {
        let key = self.key()?;
        let mut tries = Tries::begin(call.late, self.stopping);
        loop {
            let told = tries.in_time(self.ask(call, by, Some(&key))).await;
            match tries.after(told).await {
                Then::Again => {}
                Then::Answer(answer) => return answer,
            }
        }
    }

    /// What the change of this call goes by. One message is one call, so whoever has named the message has named what
    /// it changes: `ztl mcp` does, and sends it again under the same name.
    fn key(&self) -> Result<HeaderValue, Failure> {
        if let Some(key) = self.outer.headers.get(CHANGE_KEY) {
            return Ok(key.clone());
        }
        let key = ChangeKey::generate().0.to_string();
        HeaderValue::try_from(key).map_err(|error| {
            tracing::error!(%error, "a name for a change is no header");
            Failure::internal()
        })
    }

    async fn ask(
        &self,
        call: &Call,
        by: &ToolCall,
        key: Option<&HeaderValue>,
    ) -> Result<Reply, Failure> {
        let (status, json) = self.bytes(call, by, key).await?;
        if status == StatusCode::NO_CONTENT {
            return Ok(Reply::done());
        }
        Reply::read(&json).ok_or_else(|| not_ours(status))
    }

    async fn bytes(
        &self,
        call: &Call,
        by: &ToolCall,
        key: Option<&HeaderValue>,
    ) -> Result<(StatusCode, Bytes), Failure> {
        let request = self.request(call, by, key).map_err(|error| {
            tracing::error!(%error, "a tool made a request that is none");
            Failure::internal()
        })?;
        let answer = match self.router.clone().oneshot(request).await {
            Ok(answer) => answer,
            Err(never) => match never {},
        };
        read(answer).await
    }

    fn request(
        &self,
        call: &Call,
        by: &ToolCall,
        key: Option<&HeaderValue>,
    ) -> Result<Request<Body>, axum::http::Error> {
        let Parts {
            headers,
            extensions,
            ..
        } = self.outer;
        let mut request = Request::builder()
            .method(call.method.to_string().as_str())
            .uri(call.uri.as_str())
            .header(header::AUTHORIZATION, &self.caller.authorization)
            .extension(by.clone());
        for proxy in headers.get_all(FORWARDED_FOR) {
            request = request.header(FORWARDED_FOR, proxy);
        }
        if let Some(key) = key {
            request = request.header(CHANGE_KEY, key);
        }
        if let Some(address) = extensions.get::<Address>() {
            request = request.extension(*address);
        }
        match &call.body {
            Sent::Nothing => request.body(Body::empty()),
            Sent::Json(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(body.clone().into()),
            Sent::File(file) => request
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header(header::CONTENT_LENGTH, file.len())
                .body(file.clone().into()),
        }
    }
}

/// Where the connection comes from.
type Address = axum::extract::ConnectInfo<std::net::SocketAddr>;

async fn read(answer: Response) -> Result<(StatusCode, Bytes), Failure> {
    let (parts, body) = answer.into_parts();
    let body = to_bytes(body, ANSWER_LIMIT).await.map_err(|error| {
        tracing::error!(%error, "the answer of a route cannot be read");
        Failure::internal()
    })?;
    if parts.status.is_success() {
        return Ok((parts.status, body));
    }
    let failure = serde_json::from_slice(&body).ok();
    let failure = failure.and_then(Failure::from_api);
    Err(match failure {
        Some(failure) => with_wait(failure, &parts.headers),
        None => not_ours(parts.status),
    })
}

/// Something answered that is no route of the API.
fn not_ours(status: StatusCode) -> Failure {
    tracing::error!(%status, "the answer of a route is not in JSON as the API writes it");
    Failure::internal()
}

fn with_wait(failure: Failure, headers: &HeaderMap) -> Failure {
    let wait = headers.get(header::RETRY_AFTER);
    let wait = wait.and_then(|wait| wait.to_str().ok()?.parse::<u32>().ok());
    match wait {
        Some(seconds) => failure.and("retry_after", seconds),
        None => failure,
    }
}
