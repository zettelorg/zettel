//! The client's end of an event socket.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use futures_util::StreamExt as _;
use tokio::net::{TcpSocket, TcpStream};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue, StatusCode};
use tokio_tungstenite::tungstenite::{Error, Message};
use zettel_api::{WorkspaceEvent, WorkspaceId};

/// Longer than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(15);

/// What the server said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Heard {
    Event(WorkspaceEvent),
    /// Goodbye, with this code.
    Closed(u16),
    /// The connection ended without a word.
    Lost,
}

#[derive(Debug)]
pub struct Client {
    pub stream: WebSocketStream<TcpStream>,
}

/// Opens the event socket of a workspace, or returns the status of the refusal. `receive_buffer` is
/// how much the operating system takes for a client that does not read.
///
/// # Errors
///
/// Fails if there is no HTTP answer.
pub async fn open(
    server: SocketAddr,
    workspace: WorkspaceId,
    headers: &[(HeaderName, &str)],
    receive_buffer: u32,
) -> Result<Result<Client, StatusCode>> {
    let path = format!("/api/workspaces/{}/events", workspace.0);
    let opened = connect(server, &path, headers, receive_buffer).await?;
    Ok(opened.map(|stream| Client { stream }))
}

/// The same for the socket at any path.
///
/// # Errors
///
/// Fails if there is no HTTP answer.
pub async fn connect(
    server: SocketAddr,
    path: &str,
    headers: &[(HeaderName, &str)],
    receive_buffer: u32,
) -> Result<Result<WebSocketStream<TcpStream>, StatusCode>> {
    let mut request = format!("ws://{server}{path}").into_client_request()?;
    for (name, value) in headers {
        let value = HeaderValue::from_str(value)?;
        request.headers_mut().insert(name.clone(), value);
    }
    let socket = TcpSocket::new_v4()?;
    socket.set_recv_buffer_size(receive_buffer)?;
    let stream = socket.connect(server).await?;
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((stream, _)) => Ok(Ok(stream)),
        Err(Error::Http(refused)) => Ok(Err(refused.status())),
        Err(other) => Err(other.into()),
    }
}

impl Client {
    /// The next thing the server says, other than pings.
    ///
    /// # Errors
    ///
    /// Fails if it says nothing for a long time, or something that is no event.
    pub async fn next(&mut self) -> Result<Heard> {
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

    /// Fails unless this is the next thing the server says.
    ///
    /// # Errors
    ///
    /// Fails as [`Client::next`] does as well.
    pub async fn hears(&mut self, expected: WorkspaceEvent) -> Result<()> {
        self.is_told(&Heard::Event(expected)).await
    }

    /// Fails if there is an event before the end.
    ///
    /// # Errors
    ///
    /// Fails as [`Client::next`] does as well.
    pub async fn ends_with(&mut self, code: u16) -> Result<()> {
        self.is_told(&Heard::Closed(code)).await
    }

    /// Fails unless the server ends the connection in order after it has said why. A connection that is reset
    /// may take the reason with it before the client has read it.
    ///
    /// # Errors
    ///
    /// Fails if the server keeps the connection for a long time.
    pub async fn is_over(&mut self) -> Result<()> {
        let end = tokio::time::timeout(PATIENCE, self.stream.next()).await;
        match end.context("the server keeps the connection")? {
            None => Ok(()),
            Some(more) => bail!("the connection did not end in order: {more:?}"),
        }
    }

    async fn is_told(&mut self, expected: &Heard) -> Result<()> {
        let heard = self.next().await?;
        ensure!(heard == *expected, "{heard:?} instead of {expected:?}");
        Ok(())
    }
}
