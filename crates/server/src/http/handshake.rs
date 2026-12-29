//! Turning a request into a WebSocket.
//!
//! axum's own `on_upgrade` gives a socket that writes a message in one piece. What it writes from keeps the
//! size of the largest message there was, so after opening a page of 6 MB, each socket would take that much
//! for as long as it is open. This one takes the same protocol and sends a large message in parts. It also
//! gives the connection itself, which is what ends it in order (`say_why`).

use std::convert::Infallible;

use axum::body::Body;
use axum::extract::FromRequestParts;
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::Response;
use hyper::upgrade::{OnUpgrade, Upgraded};
use hyper_util::rt::TokioIo;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::handshake::derive_accept_key;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};
use tokio_util::task::TaskTracker;

/// A WebSocket on the connection of its request.
pub(crate) type Socket = WebSocketStream<TokioIo<Upgraded>>;

/// What the request has for an upgrade. Whether it asks for one correctly, axum's extractor says.
#[derive(Debug)]
pub(crate) struct Handshake {
    upgrade: Option<OnUpgrade>,
    key: Option<HeaderValue>,
}

impl<S: Sync> FromRequestParts<S> for Handshake {
    type Rejection = Infallible;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Infallible> {
        Ok(Self {
            upgrade: parts.extensions.get().cloned(),
            key: parts.headers.get(header::SEC_WEBSOCKET_KEY).cloned(),
        })
    }
}

impl Handshake {
    /// The answer that opens the socket, which reads and writes as `limits` say. `serve` gets it, in a task that a
    /// server which stops waits for.
    pub(crate) fn answer<F>(
        self,
        tasks: &TaskTracker,
        limits: WebSocketConfig,
        serve: impl FnOnce(Socket) -> F + Send + 'static,
    ) -> Response
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let Self { upgrade, key } = self;
        tasks.spawn(async move {
            // Without it, nobody is there.
            let Some(upgrade) = upgrade else { return };
            match upgrade.await {
                Ok(upgraded) => {
                    let stream = TokioIo::new(upgraded);
                    let role = Role::Server;
                    serve(WebSocketStream::from_raw_socket(stream, role, Some(limits)).await).await;
                }
                Err(error) => tracing::debug!(%error, "a client left before its socket was open"),
            }
        });
        let accept = key.map(|key| derive_accept_key(key.as_bytes()));
        let accept = accept.and_then(|accept| HeaderValue::try_from(accept).ok());
        let mut response = Response::new(Body::empty());
        *response.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
        let headers = response.headers_mut();
        headers.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
        headers.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
        headers.extend(accept.map(|accept| (header::SEC_WEBSOCKET_ACCEPT, accept)));
        response
    }
}
