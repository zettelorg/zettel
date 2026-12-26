//! What changes in a workspace, as it happens.

mod feed;
mod goodbye;
mod limits;
mod setup;
mod socket;
#[cfg(test)]
mod test_client;
mod watch;

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use tokio::sync::broadcast;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::{ApiErrorCode, WorkspaceId};
use zettel_db::Committed;

pub(crate) use self::setup::EventSockets;

use self::feed::Listener;
use self::watch::Watcher;
use crate::app_error::AppError;
use crate::auth::{AnyMember, Caller, PageScoped};
use crate::error::Refusals;
use crate::{ApiError, AppState};

/// The largest message from a client, in bytes. It has nothing to say.
const LARGEST_MESSAGE: usize = 4 * 1024;

/// How much may wait to be written to a client, in bytes. Larger than what is written at once.
const WRITE_BUFFER: usize = 256 * 1024;

/// Every commit since before it was looked at who calls. If their session ends or gets another id after
/// that, the socket hears why.
#[derive(Debug)]
pub(crate) struct Subscribed(broadcast::Receiver<Arc<Committed>>);

impl FromRequestParts<AppState> for Subscribed {
    type Rejection = Infallible;

    async fn from_request_parts(_: &mut Parts, state: &AppState) -> Result<Self, Infallible> {
        Ok(Self(state.event_sockets().subscribe(state.db())))
    }
}

pub(crate) fn routes() -> OpenApiRouter<AppState> {
    OpenApiRouter::new().routes(routes!(watch_events))
}

/// Opens a WebSocket on which the server says what changed in the workspace, so far as the caller
/// may know.
///
/// Each text frame is one `WorkspaceEvent`; load data after `ready`. The client sends nothing.
/// The server closes with 4401 when the session or token ended, 4403 when the caller is no longer
/// a member, 4404 when the workspace is deleted, and 1001, 1011, 1012 or 1013 when it is worth
/// connecting again.
#[utoipa::path(
    get,
    path = "/api/workspaces/{workspace_id}/events",
    tag = "events",
    extensions(
        ("x-audience" = json!("member")),
        ("x-token" = json!("read")),
        ("x-in-space" = json!(true)),
    ),
    params(
        ("workspace_id" = WorkspaceId, Path),
    ),
    responses(
        (status = 101, description = "The socket"),
        Refusals,
        (status = 426, response = ApiError),
    )
)]
pub(crate) async fn watch_events(
    State(state): State<AppState>,
    Subscribed(commits): Subscribed,
    PageScoped(scope, _): PageScoped<AnyMember>,
    Caller(caller): Caller,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, AppError> {
    let Ok(upgrade) = upgrade else {
        return Ok(not_a_websocket());
    };
    let place = state.event_sockets().limits.place(scope.user_id())?;
    // Taken before the answer is sent, so that a server that stops now waits for this socket as well.
    let running = state.sockets().token();
    let serve = async move |socket| {
        let sockets = state.event_sockets();
        #[cfg(test)]
        sockets.hold_back().await;
        let watcher = Watcher {
            commits,
            db: state.db().clone(),
            listener: Listener {
                caller,
                workspace: scope.workspace_id(),
            },
            loads: sockets.limits.loads(scope.workspace_id()),
        };
        socket::serve(socket, watcher, sockets.pace, state.shutdown()).await;
        drop((place, running));
    };
    Ok(limited(upgrade).on_upgrade(serve))
}

/// With the limits of every event socket.
fn limited(upgrade: WebSocketUpgrade) -> WebSocketUpgrade {
    upgrade
        .read_buffer_size(LARGEST_MESSAGE)
        .max_message_size(LARGEST_MESSAGE)
        .max_frame_size(LARGEST_MESSAGE)
        .max_write_buffer_size(WRITE_BUFFER)
}

/// For a request without what a WebSocket is opened with.
fn not_a_websocket() -> Response {
    let message = "this address has to be opened as a WebSocket";
    let mut response = ApiError::new(ApiErrorCode::BadRequest, message).into_response();
    *response.status_mut() = StatusCode::UPGRADE_REQUIRED;
    let protocol = HeaderValue::from_static("websocket");
    response.headers_mut().insert(header::UPGRADE, protocol);
    response
}
