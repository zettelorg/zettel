//! Turning a request into the WebSocket of a page.
//!
//! axum's own `on_upgrade` gives a socket that writes a message in one piece. What it writes from keeps the
//! size of the largest message there was, so after opening a page of 6 MB, each socket would take that much
//! for as long as it is open. This one takes the same protocol and sends a large message in parts.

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

/// The largest message from a browser: an update of 8 MiB, and what is before it.
const LARGEST_MESSAGE: usize = (8 << 20) + (1 << 10);
/// Each socket has this for reading, and there can be thousands.
const READ_BUFFER: usize = 8 << 10;

pub(super) type PageSocket = WebSocketStream<TokioIo<Upgraded>>;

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
    /// The answer that opens the socket. `serve` gets it, in a task that a server which stops waits for.
    pub(super) fn answer<F>(
        self,
        tasks: &TaskTracker,
        serve: impl FnOnce(PageSocket) -> F + Send + 'static,
    ) -> Response
    where
        F: Future<Output = ()> + Send + 'static,
    {
        let Self { upgrade, key } = self;
        tasks.spawn(async move {
            // Without it, nobody is there.
            let Some(upgrade) = upgrade else { return };
            match upgrade.await {
                Ok(upgraded) => serve(open(upgraded).await).await,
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

async fn open(upgraded: Upgraded) -> PageSocket {
    let config = WebSocketConfig::default()
        .read_buffer_size(READ_BUFFER)
        .max_message_size(Some(LARGEST_MESSAGE))
        .max_frame_size(Some(LARGEST_MESSAGE));
    let stream = TokioIo::new(upgraded);
    WebSocketStream::from_raw_socket(stream, Role::Server, Some(config)).await
}
