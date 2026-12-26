//! The client's end of an event socket: writing, reading, and saying goodbye.

use std::time::Duration;

use axum::extract::ws::{Message, WebSocket};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::sync::mpsc;
use tokio::time::{MissedTickBehavior, interval, sleep, timeout};
use tokio_util::sync::CancellationToken;
use zettel_api::WorkspaceEvent;

use super::goodbye::Goodbye;
use super::watch::Watcher;

/// How many events may wait for a client that does not read. One more, and it is too slow.
const WAITING: usize = 64;

/// How often things are done.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pace {
    /// Between two pings.
    pub(super) ping: Duration,
    /// A client that has not said anything for this long, not even answered a ping, is gone.
    pub(super) silence: Duration,
    /// Between two looks at whether the session or API token has expired.
    pub(super) check: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            ping: Duration::from_secs(20),
            silence: Duration::from_secs(60),
            check: Duration::from_secs(5 * 60),
        }
    }
}

/// Serves one client until it leaves, there is a reason to end it, or the server stops.
///
/// Following the commits, writing and reading go on side by side: a client that does not read keeps
/// neither itself from being signed out, nor anybody else from being told.
pub(super) async fn serve(
    socket: WebSocket,
    watcher: Watcher,
    pace: Pace,
    shutdown: &CancellationToken,
) {
    let (mut sink, mut stream) = socket.split();
    let (tell, told) = mpsc::channel(WAITING);
    let goodbye = tokio::select! {
        goodbye = watcher.run(tell, pace.check) => goodbye,
        goodbye = write(&mut sink, told, pace.ping) => goodbye,
        goodbye = read(&mut stream, pace.silence) => goodbye,
        () = shutdown.cancelled() => Goodbye::ShuttingDown,
    };
    tracing::debug!(?goodbye, "an event socket ends");
    // It ends either way.
    tokio::select! {
        () = close(sink, stream, goodbye) => {}
        () = sleep(goodbye.patience()) => {}
        // One that was told something else before gets no more time than all the others.
        () = async {
            shutdown.cancelled().await;
            sleep(Goodbye::ShuttingDown.patience()).await;
        } => {}
    }
}

async fn write(
    sink: &mut SplitSink<WebSocket, Message>,
    mut told: mpsc::Receiver<WorkspaceEvent>,
    ping: Duration,
) -> Goodbye {
    let mut pings = interval(ping);
    pings.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        let message = tokio::select! {
            Some(event) = told.recv() => match serde_json::to_string(&event) {
                Ok(text) => Message::text(text),
                Err(error) => {
                    tracing::error!(%error, "an event cannot be written");
                    return Goodbye::Failed;
                }
            },
            _ = pings.tick() => Message::Ping(Default::default()),
        };
        if sink.send(message).await.is_err() {
            return Goodbye::Gone;
        }
    }
}

/// Waits for something that ends the socket. A client only ever answers pings.
async fn read(stream: &mut SplitStream<WebSocket>, silence: Duration) -> Goodbye {
    loop {
        match timeout(silence, stream.next()).await {
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => {}
            // An error is a message that is too large or malformed, or a connection that is lost.
            Ok(Some(Ok(Message::Text(_) | Message::Binary(_)) | Err(_))) => {
                return Goodbye::Unexpected;
            }
            Ok(Some(Ok(Message::Close(_))) | None) | Err(_) => return Goodbye::Gone,
        }
    }
}

/// Says why, and waits for the answer: closing the connection while something from the client is unread
/// would take the reason away before the client has read it.
async fn close(
    mut sink: SplitSink<WebSocket, Message>,
    mut stream: SplitStream<WebSocket>,
    goodbye: Goodbye,
) {
    if let Some(frame) = goodbye.frame()
        && sink.send(Message::Close(Some(frame))).await.is_err()
    {
        return;
    }
    while let Some(Ok(_)) = stream.next().await {}
}

#[cfg(test)]
#[path = "socket_tests/mod.rs"]
pub(super) mod tests;
