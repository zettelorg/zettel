//! Accepting connections, and letting go of them.
//!
//! This does what `axum::serve` does, with limits. That one waits for the head of a request for ever, so a
//! client that sends half of one keeps its connection, and keeps the process from stopping.

use std::io::ErrorKind;
use std::net::SocketAddr;
use std::pin::pin;
use std::time::Duration;

use anyhow::Result;
use axum::Router;
use axum::extract::{ConnectInfo, Request};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::server::graceful::GracefulShutdown;
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinSet;
use tower::ServiceExt as _;
use zettel_server::AppState;

/// How long the server waits for others.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// For the head of a request, and so also for the next one on a connection that is kept open. The
    /// rest of a request has a limit of its own (`http/layers.rs`).
    pub(crate) head: Duration,
    /// For everything that is still under way when the server is told to stop.
    pub(crate) stop: Duration,
}

impl Patience {
    /// Docker kills a container 10 seconds after it asked it to stop.
    pub(crate) const DEFAULT: Self = Self {
        head: Duration::from_secs(30),
        stop: Duration::from_secs(8),
    };
}

/// Serves `app` until `stop` is ready. Then nobody new gets in, requests that are under way are finished
/// as far as `patience` allows, and the rest is cut off.
///
/// A connection that is upgraded to a WebSocket leaves here with its first answer, and gives its place
/// back. Whoever serves it runs in [`AppState::sockets`] and ends when [`AppState::shutdown`] is
/// cancelled; this waits for those tasks as well.
pub(crate) async fn serve(
    listener: TcpListener,
    app: Router,
    state: &AppState,
    patience: Patience,
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let mut http = Builder::new(TokioExecutor::new()).http1_only();
    http.http1()
        .timer(TokioTimer::new())
        .header_read_timeout(patience.head);
    let running = GracefulShutdown::new();
    let mut tasks = JoinSet::new();
    let mut stop = pin!(stop);
    loop {
        let (stream, peer, connection) = tokio::select! {
            () = &mut stop => break,
            // Forgets those that have ended.
            Some(_) = tasks.join_next() => continue,
            admitted = admit(&listener, state) => match admitted? {
                Some(admitted) => admitted,
                None => continue,
            },
        };
        let app = app.clone();
        let service = service_fn(move |mut request: Request<Incoming>| {
            // For sessions and limits.
            request.extensions_mut().insert(ConnectInfo(peer));
            app.clone().oneshot(request)
        });
        let served = http.serve_connection_with_upgrades(TokioIo::new(stream), service);
        let served = running.watch(served.into_owned());
        tasks.spawn(async move {
            if let Err(error) = served.await {
                // The client went away, or sent something that is not HTTP.
                tracing::debug!(error, "a connection ended early");
            }
            drop(connection);
        });
    }
    drop(listener);
    state.shutdown().cancel();
    let finished = async {
        running.shutdown().await;
        state.sockets().close();
        state.sockets().wait().await;
    };
    if tokio::time::timeout(patience.stop, finished).await.is_err() {
        tracing::warn!("some connections did not finish in time and are cut off");
    }
    Ok(())
}

/// The next client, or `None` if they have too many connections already, or gave up.
async fn admit(
    listener: &TcpListener,
    state: &AppState,
) -> Result<Option<(TcpStream, SocketAddr, impl Drop + Send + use<>)>> {
    let connections = state.limits().connections();
    let place = connections.place().await?;
    let (stream, peer) = match listener.accept().await {
        Ok(accepted) => accepted,
        Err(error) => {
            recover(&error).await;
            return Ok(None);
        }
    };
    let trusted = &state.config().trusted_proxies;
    let connection = connections.admit(place, peer.ip(), trusted);
    Ok(connection.map(|connection| (stream, peer, connection)))
}

/// After a failed `accept`. Some say that one client is gone, and the others that something is used up,
/// such as file descriptors: then trying again at once would only use up the processor as well.
async fn recover(error: &std::io::Error) {
    let is_about_one_client = matches!(
        error.kind(),
        ErrorKind::ConnectionRefused | ErrorKind::ConnectionAborted | ErrorKind::ConnectionReset
    );
    if !is_about_one_client {
        tracing::error!(%error, "cannot accept connections");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
}

#[cfg(test)]
#[path = "serve_tests.rs"]
mod tests;
