//! A network that breaks at one exact place: it stands before the server, knows where each request begins and
//! ends, and writes down how often each one came.

use std::fmt;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use anyhow::{Context as _, Result, ensure};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _, copy_bidirectional};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::Settings;
use crate::port::free_address;
use crate::wire::each_client;

/// Whether a request came on a connection that had one before.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connection {
    New,
    Kept,
}

/// How much of a request the server got.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Came {
    NotAtAll,
    InPart,
    Whole,
}

/// A request that a client sent.
#[derive(Debug, Clone)]
pub struct Asked {
    /// `POST /api/mcp`
    pub line: String,
    pub body: String,
    pub connection: Connection,
    pub came: Came,
}

/// Where a connection breaks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The client has sent the request, and the server gets nothing of it.
    BeforeTheRequest,
    InTheRequest,
    /// The server has the request, and has not answered yet.
    WhileItIsDone,
    /// The server has done it, and nothing of its answer arrives.
    BeforeTheAnswer,
    AfterTheStatusLine,
    InTheHeaders,
    InTheBody,
}

impl Moment {
    pub const ALL: [Self; 7] = [
        Self::BeforeTheRequest,
        Self::InTheRequest,
        Self::WhileItIsDone,
        Self::BeforeTheAnswer,
        Self::AfterTheStatusLine,
        Self::InTheHeaders,
        Self::InTheBody,
    ];

    /// How much of the request the server gets.
    #[must_use]
    pub fn came(self) -> Came {
        match self {
            Self::BeforeTheRequest => Came::NotAtAll,
            Self::InTheRequest => Came::InPart,
            Self::WhileItIsDone
            | Self::BeforeTheAnswer
            | Self::AfterTheStatusLine
            | Self::InTheHeaders
            | Self::InTheBody => Came::Whole,
        }
    }

    /// How much of `answer` arrives, once enough of it is there to say.
    fn end_in(self, answer: &[u8]) -> Option<usize> {
        let status_line = after(answer, b"\r\n");
        let head = after(answer, b"\r\n\r\n");
        match self {
            Self::BeforeTheRequest | Self::InTheRequest | Self::WhileItIsDone => Some(0),
            Self::BeforeTheAnswer => (!answer.is_empty()).then_some(0),
            Self::AfterTheStatusLine => status_line,
            Self::InTheHeaders => Some(usize::midpoint(status_line?, head?)),
            Self::InTheBody => Some(head? + 1).filter(|end| *end <= answer.len()),
        }
    }
}

/// Which request is meant.
type Meant = Box<dyn Fn(&Asked) -> bool + Send>;

struct Shared {
    target: SocketAddr,
    cut: Mutex<Option<(Moment, Meant)>>,
    seen: Mutex<Vec<Asked>>,
    /// Changes when every connection is to be closed.
    idle: watch::Sender<u32>,
}

/// Passes everything on to a server.
pub struct Tap {
    address: SocketAddr,
    shared: Arc<Shared>,
    _connections: JoinSet<()>,
}

impl fmt::Debug for Tap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut shown = f.debug_struct("Tap");
        shown.field("address", &self.address);
        shown.finish_non_exhaustive()
    }
}

impl Tap {
    /// Stands before the server with these settings, which are then those of a server that people reach here.
    ///
    /// # Errors
    ///
    /// Fails without a free port.
    pub async fn before(server: Settings) -> Result<(Self, Settings)> {
        let address = free_address()?;
        let shared = Arc::new(Shared {
            target: server.address(),
            cut: Mutex::new(None),
            seen: Mutex::default(),
            idle: watch::Sender::new(0),
        });
        let passing = Arc::clone(&shared);
        let connections =
            each_client(address, move |client| serve(client, Arc::clone(&passing))).await?;
        let tap = Self {
            address,
            shared,
            _connections: connections,
        };
        let settings = server.set("ZETTEL_PUBLIC_URL", tap.url());
        Ok((tap, settings))
    }

    /// How people reach the server.
    #[must_use]
    pub fn url(&self) -> String {
        format!("http://{}", self.address)
    }

    /// Breaks the connection of the next request that is meant, and of no other.
    pub fn cut(&self, moment: Moment, meant: impl Fn(&Asked) -> bool + Send + 'static) {
        *lock(&self.shared.cut) = Some((moment, Box::new(meant)));
    }

    /// Closes every connection, as a server does with those that nothing came on for a while. Nothing may be
    /// under way.
    pub fn close_idle(&self) {
        self.shared.idle.send_modify(|times| *times += 1);
    }

    /// Every request since the last time that this was called. What was to be cut has to have come.
    ///
    /// # Errors
    ///
    /// Fails if it has not.
    pub fn seen(&self) -> Result<Vec<Asked>> {
        let left = lock(&self.shared.cut).is_some();
        ensure!(!left, "nothing came that was to be cut");
        Ok(std::mem::take(&mut *lock(&self.shared.seen)))
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    /// Writes a request down. Where to break its connection, if it is the one that is meant.
    fn note(&self, mut asked: Asked) -> Option<Moment> {
        let mut armed = lock(&self.cut);
        let cut = armed.take_if(|(_, meant)| meant(&asked));
        let moment = cut.map(|(moment, _)| moment);
        asked.came = moment.map_or(Came::Whole, Moment::came);
        lock(&self.seen).push(asked);
        moment
    }
}

/// The place after the first `end`.
fn after(text: &[u8], end: &[u8]) -> Option<usize> {
    let at = text.windows(end.len()).position(|part| part == end)?;
    Some(at + end.len())
}

/// A request as it came, byte for byte.
struct Raw {
    bytes: Vec<u8>,
    /// Where its body begins.
    body: usize,
}

impl Raw {
    fn head(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.bytes[..self.body])
    }

    fn asks_for_a_socket(&self) -> bool {
        self.head().to_ascii_lowercase().contains("\r\nupgrade:")
    }

    fn asked(&self, connection: Connection) -> Asked {
        let head = self.head();
        let mut words = head.split(' ');
        let words = [words.next(), words.next()].map(Option::unwrap_or_default);
        Asked {
            line: words.join(" "),
            body: String::from_utf8_lossy(&self.bytes[self.body..]).into_owned(),
            connection,
            came: Came::Whole,
        }
    }
}

/// Reads one request to its end. `None` when the client has gone. What comes after it stays in `rest`.
async fn read_request(client: &mut TcpStream, rest: &mut Vec<u8>) -> Result<Option<Raw>> {
    loop {
        if let Some(body) = after(rest, b"\r\n\r\n") {
            let end = body + length_of_body(&String::from_utf8_lossy(&rest[..body]))?;
            if rest.len() >= end {
                let bytes = rest.drain(..end).collect();
                return Ok(Some(Raw { bytes, body }));
            }
        }
        if client.read_buf(rest).await? == 0 {
            return Ok(None);
        }
    }
}

fn length_of_body(head: &str) -> Result<usize> {
    let headers = head.lines().filter_map(|line| line.split_once(':'));
    for (name, value) in headers {
        ensure!(
            !name.eq_ignore_ascii_case("transfer-encoding"),
            "a request in pieces, which no client here sends"
        );
        if name.eq_ignore_ascii_case("content-length") {
            return value.trim().parse().context("a length");
        }
    }
    Ok(0)
}

async fn serve(mut client: TcpStream, shared: Arc<Shared>) -> Result<()> {
    let mut idle = shared.idle.subscribe();
    let mut server = TcpStream::connect(shared.target).await?;
    client.set_nodelay(true)?;
    server.set_nodelay(true)?;
    let mut rest = Vec::new();
    let mut connection = Connection::New;
    loop {
        let Some(request) = read_request(&mut client, &mut rest).await? else {
            return Ok(());
        };
        let cut = shared.note(request.asked(connection));
        let sent = match cut.map(Moment::came) {
            Some(Came::NotAtAll) => 0,
            Some(Came::InPart) => request.bytes.len() - 1,
            Some(Came::Whole) | None => request.bytes.len(),
        };
        server.write_all(&request.bytes[..sent]).await?;
        if let Some(moment) = cut {
            return pass_in_part(&mut client, &mut server, moment).await;
        }
        if request.asks_for_a_socket() {
            copy_bidirectional(&mut client, &mut server).await?;
            return Ok(());
        }
        let goes_on = tokio::select! {
            goes_on = pass_answer(&mut client, &mut server, &mut rest) => goes_on?,
            _ = idle.changed() => false,
        };
        if !goes_on {
            return Ok(());
        }
        connection = Connection::Kept;
    }
}

/// Passes on as much of the answer as is meant to arrive. The connections end when this returns.
async fn pass_in_part(
    client: &mut TcpStream,
    server: &mut TcpStream,
    moment: Moment,
) -> Result<()> {
    let mut answer = Vec::new();
    let end = loop {
        if let Some(end) = moment.end_in(&answer) {
            break end;
        }
        ensure!(server.read_buf(&mut answer).await? > 0, "no answer");
    };
    client.write_all(&answer[..end]).await?;
    Ok(())
}

/// Passes on the answer, until the client begins its next request. Whether there may be one.
async fn pass_answer(
    client: &mut TcpStream,
    server: &mut TcpStream,
    rest: &mut Vec<u8>,
) -> Result<bool> {
    let mut answer = vec![0; 64 * 1024];
    loop {
        tokio::select! {
            count = server.read(&mut answer) => match count? {
                0 => return Ok(false),
                count => client.write_all(&answer[..count]).await?,
            },
            count = client.read_buf(rest) => return Ok(count? > 0),
        }
    }
}
