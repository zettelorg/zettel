//! For the addresses that are only opened as a WebSocket, and for the end of one.

use std::time::Duration;

use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use tokio::time::sleep;
use zettel_api::ApiErrorCode;

use crate::ApiError;

/// For a request without what a WebSocket is opened with.
pub(crate) fn upgrade_required() -> Response {
    let message = "this address has to be opened as a WebSocket";
    let mut response = ApiError::new(ApiErrorCode::BadRequest, message).into_response();
    *response.status_mut() = StatusCode::UPGRADE_REQUIRED;
    let protocol = HeaderValue::from_static("websocket");
    response.headers_mut().insert(header::UPGRADE, protocol);
    response
}

/// How often things are done on a socket that is open.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Pace {
    /// Between two pings.
    pub(crate) ping: Duration,
    /// A client that has not said anything for this long, not even answered a ping, is gone.
    pub(crate) silence: Duration,
    /// Between two looks at whether the session or API token has expired.
    pub(crate) check: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            ping: Duration::from_secs(20),
            silence: Duration::from_secs(60),
            check: Duration::from_mins(5),
        }
    }
}

/// How long clients have for the last word when the server stops.
const WHEN_STOPPING: Duration = Duration::from_secs(1);

/// Says goodbye to a client and waits for its answer, for `patience` at most. One that was told something else
/// before the server began to stop gets no more time after that than all the others.
pub(crate) async fn last_word(
    goodbye: impl Future<Output = ()>,
    patience: Duration,
    stopping: impl Future<Output = ()>,
) {
    let hurry = async {
        stopping.await;
        sleep(WHEN_STOPPING).await;
    };
    // The socket ends either way.
    tokio::select! {
        () = goodbye => {}
        () = sleep(patience) => {}
        () = hurry => {}
    }
}
