//! Requests to the API, inside the process. They go through the whole router, so whatever it checks for a
//! request from outside, it checks for these.

use axum::Router;
use axum::body::{Body, Bytes, to_bytes};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderName, Request, StatusCode, header};
use axum::response::Response;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tower::ServiceExt as _;
use zettel_api::CHANGE_KEY;
use zettel_ops::Method;

use crate::Caller;
use crate::failure::Failure;
use crate::input::{Call, Sent};
use crate::reply::Reply;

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
}

impl Api<'_> {
    /// What the route answers, for a client.
    pub(crate) async fn send(&self, call: Call) -> Result<Reply, Failure> {
        let (status, json) = self.ask(call).await?;
        if status == StatusCode::NO_CONTENT {
            return Ok(Reply::done());
        }
        Reply::read(&json).ok_or_else(|| not_ours(status))
    }

    /// What the route answers, for this crate. Not for the text of a page or a list, which can be long, unless the route
    /// says how long that can be, as the one for the tree does.
    pub(crate) async fn get<T: DeserializeOwned>(&self, call: Call) -> Result<T, Failure> {
        let (_, json) = self.ask(call).await?;
        serde_json::from_slice(&json).map_err(|error| {
            tracing::error!(%error, "a route does not answer with its type");
            Failure::internal()
        })
    }

    /// What a route sends that succeeds.
    async fn ask(&self, call: Call) -> Result<(StatusCode, Bytes), Failure> {
        let request = self.request(call).map_err(|error| {
            tracing::error!(%error, "a tool made a request that is none");
            Failure::internal()
        })?;
        let answer = match self.router.clone().oneshot(request).await {
            Ok(answer) => answer,
            Err(never) => match never {},
        };
        read(answer).await
    }

    fn request(&self, call: Call) -> Result<Request<Body>, axum::http::Error> {
        let Parts {
            headers,
            extensions,
            ..
        } = self.outer;
        let changes = call.method != Method::Get;
        let mut request = Request::builder()
            .method(call.method.to_string().as_str())
            .uri(call.uri)
            .header(header::AUTHORIZATION, &self.caller.authorization);
        for proxy in headers.get_all(FORWARDED_FOR) {
            request = request.header(FORWARDED_FOR, proxy);
        }
        // One message is one call, so its key names what that call changes.
        if let Some(key) = headers.get(CHANGE_KEY).filter(|_| changes) {
            request = request.header(CHANGE_KEY, key);
        }
        if let Some(address) = extensions.get::<Address>() {
            request = request.extension(*address);
        }
        if let Some(approval) = call.approval {
            request = request.extension(approval);
        }
        match call.body {
            Sent::Nothing => request.body(Body::empty()),
            Sent::Json(body) => request
                .header(header::CONTENT_TYPE, "application/json")
                .body(Value::Object(body).to_string().into()),
            Sent::File(file) => request
                .header(header::CONTENT_TYPE, "application/octet-stream")
                .header(header::CONTENT_LENGTH, file.len())
                .body(file.into()),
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
