//! What changes in a workspace, as it happens.

mod feed;
mod goodbye;
mod limits;
mod setup;
mod socket;
mod watch;

use std::convert::Infallible;
use std::sync::Arc;

use axum::extract::ws::WebSocketUpgrade;
use axum::extract::ws::rejection::WebSocketUpgradeRejection;
use axum::extract::{FromRequestParts, State};
use axum::http::request::Parts;
use axum::response::Response;
use tokio::sync::broadcast;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use utoipa_axum::router::OpenApiRouter;
use utoipa_axum::routes;
use zettel_api::WorkspaceId;
use zettel_db::Committed;

pub(crate) use self::setup::EventSockets;

use self::feed::Listener;
use self::watch::Watcher;
use crate::app_error::AppError;
use crate::auth::{AnyMember, Caller, PageScoped};
use crate::error::Refusals;
use crate::http::Handshake;
use crate::{ApiError, AppState, http};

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
    handshake: Handshake,
    upgrade: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, AppError> {
    if upgrade.is_err() {
        return Ok(http::upgrade_required());
    }
    let place = state.event_sockets().limits.place(scope.user_id())?;
    let tasks = state.sockets().clone();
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
        drop(place);
    };
    // The task is there before the answer is sent, so that a server that stops now waits for this socket as well.
    Ok(handshake.answer(&tasks, limits(), serve))
}

/// The limits of every event socket.
fn limits() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(LARGEST_MESSAGE)
        .max_message_size(Some(LARGEST_MESSAGE))
        .max_frame_size(Some(LARGEST_MESSAGE))
        .max_write_buffer_size(WRITE_BUFFER)
}
