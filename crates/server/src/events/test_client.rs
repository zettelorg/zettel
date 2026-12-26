//! The client's end of an event socket, for the tests here and in `tests/events.rs`.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context as _, Result, bail};
use axum::http::{HeaderName, HeaderValue, StatusCode};
use futures_util::StreamExt as _;
use tokio::net::{TcpSocket, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::{Error, Message};
use zettel_api::{WorkspaceEvent, WorkspaceId};

/// Longer than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(15);

/// What the server said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Heard {
    Event(WorkspaceEvent),
    /// Goodbye, with this code.
    Closed(u16),
    /// The connection ended without a word.
    Lost,
}

#[derive(Debug)]
pub(crate) struct Client {
    pub(crate) stream: WebSocketStream<TcpStream>,
}

/// Opens the event socket of a workspace, or returns the status of the refusal. `receive_buffer` is
/// how much the operating system takes for a client that does not read.
pub(crate) async fn open(
    server: SocketAddr,
    workspace: WorkspaceId,
    headers: &[(HeaderName, &str)],
    receive_buffer: u32,
) -> Result<Result<Client, StatusCode>> {
    let uri = format!("ws://{server}/api/workspaces/{}/events", workspace.0);
    let mut request = uri.into_client_request()?;
    for (name, value) in headers {
        let value = HeaderValue::from_str(value)?;
        request.headers_mut().insert(name.clone(), value);
    }
    let socket = TcpSocket::new_v4()?;
    socket.set_recv_buffer_size(receive_buffer)?;
    let stream = socket.connect(server).await?;
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((stream, _)) => Ok(Ok(Client { stream })),
        Err(Error::Http(refused)) => Ok(Err(refused.status())),
        Err(other) => Err(other.into()),
    }
}

impl Client {
    /// The next thing the server says, other than pings.
    pub(crate) async fn next(&mut self) -> Result<Heard> {
        loop {
            let message = tokio::time::timeout(PATIENCE, self.stream.next()).await;
            return Ok(match message.context("the server says nothing")? {
                Some(Ok(Message::Text(text))) => Heard::Event(serde_json::from_str(&text)?),
                Some(Ok(Message::Close(frame))) => {
                    Heard::Closed(frame.context("closed without a code")?.code.into())
                }
                Some(Ok(Message::Ping(_))) => continue,
                Some(Ok(other)) => bail!("unexpected: {other:?}"),
                Some(Err(_)) | None => Heard::Lost,
            });
        }
    }
}
