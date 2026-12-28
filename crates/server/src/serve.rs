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
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::{TcpListener, TcpSocket, TcpStream};
use tokio::task::JoinSet;
use tower::ServiceExt as _;
use zettel_server::{AppState, Taking};

use crate::stall::StallLimit;

/// How long the server waits for others.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Patience {
    /// For a client that does nothing: one that does not finish the head of a request, or send the next
    /// one on a connection that is kept open, and one that does not read its answer. The body of a
    /// request has a limit of its own (`http/layers.rs`).
    pub(crate) idle: Duration,
    /// For a visitor who takes an answer that keeps something from others. Whenever the server has waited so long for
    /// them in all, they have to have taken what a line of 128 kbit/s carries in that time: on this connection, or for
    /// files on all of theirs.
    pub(crate) slow: Duration,
    /// For everything that is still under way when the server is told to stop.
    pub(crate) stop: Duration,
}

impl Patience {
    /// Docker kills a container 10 seconds after it asked it to stop.
    pub(crate) const DEFAULT: Self = Self {
        idle: Duration::from_secs(30),
        // As for uploads. A train may go through a tunnel.
        slow: Duration::from_secs(60),
        stop: Duration::from_secs(8),
    };
}

/// How many connections may wait to be accepted. After a restart, every open browser comes back at once. The
/// system drops whoever finds no room, and they try again a second later. It may allow fewer
/// (`net.core.somaxconn`), but not fewer than this on any Linux since 5.4.
const QUEUE: u32 = 4096;

/// Listens at an address. Call it inside a runtime.
pub(crate) fn listen(address: SocketAddr) -> std::io::Result<TcpListener> {
    let socket = if address.is_ipv4() {
        TcpSocket::new_v4()
    } else {
        TcpSocket::new_v6()
    }?;
    // As `TcpListener::bind` does. Otherwise a server cannot start again while connections of the one before
    // it are still closing. On Windows it would let a second one listen at the same address.
    #[cfg(not(windows))]
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    socket.listen(QUEUE)
}

/// Serves `app` until `stop` is ready. Then nobody new gets in, requests that are under way are finished
/// as far as `patience` allows, and the rest is cut off.
///
/// Only HTTP/1.1. HTTP/2 would need limits of its own for clients that open a connection and say nothing. A
/// proxy that speaks it with browsers speaks HTTP/1.1 with this server.
///
/// A connection that is upgraded to a WebSocket leaves here with its first answer, and gives its place
/// back. Whoever serves it runs in [`AppState::sockets`] and ends when [`AppState::shutdown`] is
/// cancelled, or, for a page, when its room is closed; this waits for those tasks as well.
pub(crate) async fn serve(
    listener: TcpListener,
    app: Router,
    state: &AppState,
    patience: Patience,
    stop: impl Future<Output = ()>,
) -> Result<()> {
    // Not the `auto` builder of hyper-util: for connections that can be upgraded it ignores
    // `http1_only`, and speaks HTTP/2 all the same.
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(patience.idle);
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
        let taking = Taking::new(patience.slow);
        let haste = taking.haste();
        let service = service_fn(move |mut request: Request<Incoming>| {
            // For sessions and limits.
            request.extensions_mut().insert(ConnectInfo(peer));
            request.extensions_mut().insert(haste.clone());
            app.clone().oneshot(request)
        });
        let stream = TokioIo::new(StallLimit::new(stream, patience.idle, taking));
        let served = http.serve_connection(stream, service).with_upgrades();
        let stopping = state.shutdown().clone();
        tasks.spawn(async move {
            let mut served = pin!(served);
            let ended = tokio::select! {
                ended = served.as_mut() => ended,
                () = stopping.cancelled() => {
                    // Finishes the request that is under way, and takes no other.
                    served.as_mut().graceful_shutdown();
                    served.await
                }
            };
            if let Err(error) = ended {
                // The client went away, or sent something that is not HTTP.
                tracing::debug!(%error, "a connection ended early");
            }
            drop(connection);
        });
    }
    drop(listener);
    state.shutdown().cancel();
    let finished = async {
        // Requests that change a page get their answer from its room, and rooms close when they have saved
        // everything. So these end together, and the sockets of pages after their rooms.
        tokio::join!(state.collab().stop(), async {
            while tasks.join_next().await.is_some() {}
        });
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
) -> Result<Option<(TcpStream, SocketAddr, impl Send + use<>)>> {
    let connections = state.limits().connections();
    let place = connections.place().await?;
    let (stream, peer) = match listener.accept().await {
        Ok(accepted) => accepted,
        Err(error) => {
            recover(&error).await;
            return Ok(None);
        }
    };
    if let Err(error) = prepare(&stream) {
        // The client has gone already.
        tracing::debug!(%error, "a connection ended early");
        return Ok(None);
    }
    let trusted = &state.config().trusted_proxies;
    let connection = connections.admit(place, peer.ip(), trusted);
    Ok(connection.map(|connection| (stream, peer, connection)))
}

/// How many bytes may wait in the system until they can be sent. Without this it is up to 4 MiB for a client that
/// does not read, for each connection, and that counts for the limit of the container.
#[cfg(target_os = "linux")]
const UNSENT: u32 = 128 << 10;

fn prepare(stream: &TcpStream) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    socket2::SockRef::from(stream).set_tcp_notsent_lowat(UNSENT)?;
    // An answer in two small parts would otherwise wait with the second until the client has confirmed the
    // first, for which that takes its time: 40 ms.
    stream.set_nodelay(true)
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
