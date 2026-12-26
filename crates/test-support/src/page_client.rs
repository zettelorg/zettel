//! A browser with a page open, over TCP.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context as _, Result, bail, ensure};
use futures_util::{SinkExt as _, StreamExt as _};
use tokio::net::{TcpSocket, TcpStream};
use tokio::time::timeout;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest as _;
use tokio_tungstenite::tungstenite::http::{HeaderName, HeaderValue, StatusCode, header};
use tokio_tungstenite::tungstenite::{Bytes, Error, Message};
use zettel_api::{AccessLevel, EditRefusal, PageId, PageServerMessage, WorkspaceId};

use crate::Browser;
use crate::fixtures::Actor;

/// Longer than anything here takes, even on a busy machine.
const PATIENCE: Duration = Duration::from_secs(30);
/// How much the operating system takes for a client that does not read.
pub const ROOMY: u32 = 256 * 1024;

/// Where a page is.
#[derive(Debug, Clone, Copy)]
pub struct Address {
    pub server: SocketAddr,
    pub workspace: WorkspaceId,
    pub page: PageId,
}

/// How a socket ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    Closed(u16),
    /// The connection ended without a word.
    Lost,
}

#[derive(Debug)]
pub struct PageClient {
    pub browser: Browser,
    pub stream: WebSocketStream<TcpStream>,
    pub gone: Option<Gone>,
}

/// Opens the socket of a page as `actor` at a browser, or returns the status of the refusal.
pub async fn connect(
    at: Address,
    actor: &Actor,
    receive_buffer: u32,
) -> Result<Result<WebSocketStream<TcpStream>, StatusCode>> {
    let cookie = actor.cookie();
    connect_with(at, (header::COOKIE, &cookie), receive_buffer).await
}

pub async fn connect_with(
    at: Address,
    (name, value): (HeaderName, &str),
    receive_buffer: u32,
) -> Result<Result<WebSocketStream<TcpStream>, StatusCode>> {
    let Address {
        server,
        workspace,
        page,
    } = at;
    let (workspace, page) = (workspace.0, page.0);
    let uri = format!("ws://{server}/api/workspaces/{workspace}/pages/{page}/socket");
    let mut request = uri.into_client_request()?;
    let headers = request.headers_mut();
    headers.insert(name, HeaderValue::from_str(value)?);
    // What a browser says of a page of this server.
    headers.insert("sec-fetch-site", HeaderValue::from_static("same-origin"));
    let socket = TcpSocket::new_v4()?;
    socket.set_recv_buffer_size(receive_buffer)?;
    let stream = socket.connect(server).await?;
    match tokio_tungstenite::client_async(request, stream).await {
        Ok((stream, _)) => Ok(Ok(stream)),
        Err(Error::Http(refused)) => Ok(Err(refused.status())),
        Err(other) => Err(other.into()),
    }
}

impl PageClient {
    /// Opens a page with what `browser` has, and joins. It may be closed instead: see [`PageClient::gone`].
    pub async fn join(at: Address, actor: &Actor, mut browser: Browser) -> Result<Self> {
        let opened = connect(at, actor, ROOMY).await?;
        let stream = opened.map_err(|status| anyhow::anyhow!("refused with {status}"))?;
        let join = browser.join()?;
        let mut client = Self {
            browser,
            stream,
            gone: None,
        };
        client.send(join).await?;
        Ok(client)
    }

    /// The same, until the page may be edited. Then it sends what it has not sent.
    pub async fn open(at: Address, actor: &Actor, browser: Browser) -> Result<Self> {
        let mut client = Self::join(at, actor, browser).await?;
        client.until(|client| client.level().is_some()).await?;
        client.send_all().await?;
        Ok(client)
    }

    pub async fn send(&mut self, frame: Bytes) -> Result<()> {
        Ok(self.stream.send(Message::Binary(frame)).await?)
    }

    pub async fn send_all(&mut self) -> Result<()> {
        for frame in self.browser.unsent() {
            self.send(frame).await?;
        }
        Ok(())
    }

    /// Types a line at the top, and sends it.
    pub async fn write(&mut self, line: &str) -> Result<()> {
        self.browser.type_line(line)?;
        self.send_all().await
    }

    /// Hears one thing. `false` when the socket is gone.
    async fn hear_one(&mut self) -> Result<bool> {
        match self.stream.next().await {
            Some(Ok(Message::Binary(frame))) => self.browser.hear(&frame)?,
            Some(Ok(Message::Close(frame))) => {
                let code = frame.context("closed without a code")?.code;
                self.gone = Some(Gone::Closed(code.into()));
                // So that the server does not wait for the answer.
                let _ = self.stream.flush().await;
                return Ok(false);
            }
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => {}
            Some(Ok(other)) => bail!("unexpected: {other:?}"),
            Some(Err(_)) | None => {
                self.gone.get_or_insert(Gone::Lost);
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// Hears everything until something is so.
    pub async fn until(&mut self, is_so: impl Fn(&Self) -> bool) -> Result<()> {
        let hearing = async {
            while !is_so(self) {
                let goes_on = self.hear_one().await?;
                ensure!(goes_on || is_so(self), "it is gone: {:?}", self.gone);
            }
            Ok(())
        };
        timeout(PATIENCE, hearing)
            .await
            .context("it never was so")?
    }

    /// Until everything that was typed is confirmed.
    pub async fn saved(&mut self) -> Result<()> {
        self.until(|client| client.browser.unsettled() == 0).await
    }

    /// Until the server ends it.
    pub async fn end(&mut self) -> Result<Gone> {
        self.until(|client| client.gone.is_some()).await?;
        self.gone.context("it goes on")
    }

    /// Hears everything that comes in this time.
    pub async fn listen(&mut self, time: Duration) -> Result<()> {
        let hearing = async {
            while self.hear_one().await? {}
            anyhow::Ok(())
        };
        match timeout(time, hearing).await {
            Ok(ended) => ended,
            Err(_elapsed) => Ok(()),
        }
    }

    /// What the person may do, as they were told last.
    pub fn level(&self) -> Option<AccessLevel> {
        let mut said = self.browser.said.iter().rev();
        said.find_map(|message| match message {
            PageServerMessage::Ready { level } | PageServerMessage::Level { level } => Some(*level),
            PageServerMessage::Refused { .. } | PageServerMessage::Storage { .. } => None,
        })
    }

    pub fn refusal(&self) -> Option<EditRefusal> {
        let mut said = self.browser.said.iter();
        said.find_map(|message| match message {
            PageServerMessage::Refused { reason, .. } => Some(*reason),
            PageServerMessage::Ready { .. }
            | PageServerMessage::Level { .. }
            | PageServerMessage::Storage { .. } => None,
        })
    }

    pub fn lines(&self) -> Vec<String> {
        self.browser.lines().unwrap_or_default()
    }
}
