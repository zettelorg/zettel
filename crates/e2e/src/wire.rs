//! A network that fails on demand: it stands between two programs and passes on what they say.

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::port::free_address;

/// What is wrong with the network.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Everything takes this much longer, in both directions.
    Slow(Duration),
    /// Nothing arrives any more, and nobody is told.
    Silent,
    /// That becomes of one `COMMIT` that is sent to Postgres: the next one of a transaction which has
    /// said these words since this was set. Then all is well again.
    ///
    /// A server has more connections than the one of the change that a test makes: its workers store
    /// things at any time. The words tell the transaction of the change from theirs.
    Commit(Commit, Words),
}

/// What becomes of a `COMMIT`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Commit {
    /// It is lost on the way, and the connection with it.
    Lost,
    /// Postgres does it, and only its answer is lost, with the connection.
    Unanswered,
}

impl Commit {
    /// For the transaction that says this: a title that it stores, a line that somebody has typed, the
    /// id of whoever makes the change.
    #[must_use]
    pub fn of(self, said: impl AsRef<[u8]>) -> Fault {
        Fault::Commit(self, Words(said.as_ref().into()))
    }

    /// For whoever is next, in a test in which everybody writes.
    #[must_use]
    pub fn of_anybody(self) -> Fault {
        self.of(b"")
    }
}

/// Bytes that a transaction sends. None: every transaction has said them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words(Arc<[u8]>);

/// What is wrong now, and whether the one `COMMIT` that it is for has come.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Now {
    fault: Fault,
    /// A connection is losing its `COMMIT`: no other one loses one for the same fault.
    is_taken: bool,
}

/// What a connection has said in the transaction that it is in.
#[derive(Debug, Default)]
struct Heard {
    /// The words of a fault, if they were among it.
    said: Option<Words>,
    /// The end of the last packet: words can be in two.
    end: Vec<u8>,
}

fn has(said: &[u8], word: &[u8]) -> bool {
    word.is_empty() || said.windows(word.len()).any(|window| window == word)
}

impl Heard {
    /// Listens to a packet. What becomes of the `COMMIT` in it, if it has one that this fault is for:
    /// that of a transaction which has said its words.
    fn hears(&mut self, packet: &[u8], fault: &Fault) -> Option<Commit> {
        if has(packet, b"BEGIN") {
            *self = Self::default();
        }
        let is_commit = has(packet, b"COMMIT");
        let mut theirs = None;
        if let Fault::Commit(commit, words) = fault {
            let all = [self.end.as_slice(), packet].concat();
            if has(&all, &words.0) {
                self.said = Some(words.clone());
            }
            let kept = all.len().saturating_sub(words.0.len().saturating_sub(1));
            self.end = all.get(kept..).unwrap_or_default().to_vec();
            let is_theirs = is_commit && self.said.as_ref() == Some(words);
            theirs = is_theirs.then_some(*commit);
        }
        if is_commit || has(packet, b"ROLLBACK") {
            *self = Self::default();
        }
        theirs
    }
}

/// Passes on every connection to `target`. When it is dropped, all of them end.
#[derive(Debug)]
pub struct Wire {
    address: SocketAddr,
    target: (String, u16),
    now: watch::Sender<Now>,
    connections: JoinSet<()>,
}

impl Wire {
    /// Begins to pass on what arrives at an address of its own.
    ///
    /// # Errors
    ///
    /// Fails without a free port.
    pub async fn to((host, port): (impl ToString, u16)) -> Result<Self> {
        let mut wire = Self {
            address: free_address()?,
            target: (host.to_string(), port),
            now: watch::Sender::new(Now::with(Fault::None)),
            connections: JoinSet::new(),
        };
        wire.mend().await?;
        Ok(wire)
    }

    /// Where to connect to instead of the target.
    #[must_use]
    pub fn address(&self) -> SocketAddr {
        self.address
    }

    pub fn set(&self, fault: Fault) {
        self.now.send_replace(Now::with(fault));
    }

    /// Waits until a fault that happens once has happened.
    ///
    /// # Errors
    ///
    /// Fails if it does not.
    pub async fn has_failed(&self) -> Result<()> {
        let mut now = self.now.subscribe();
        let over = now.wait_for(|now| now.fault == Fault::None);
        let over = tokio::time::timeout(Duration::from_secs(20), over).await;
        over.context("nothing was sent that could fail")??;
        Ok(())
    }

    /// Ends every connection, and lets in no other, as if nobody were there.
    pub async fn cut(&mut self) {
        self.connections.shutdown().await;
    }

    /// Lets connections in again.
    ///
    /// # Errors
    ///
    /// Fails if somebody else listens at the address now.
    pub async fn mend(&mut self) -> Result<()> {
        self.set(Fault::None);
        let (target, now) = (self.target.clone(), self.now.clone());
        self.connections = each_client(self.address, move |client| {
            pass_on(client, target.clone(), now.clone())
        })
        .await?;
        Ok(())
    }
}

/// Listens at `address`, and does this with every client that comes, until the returned set is dropped.
pub(crate) async fn each_client<F>(
    address: SocketAddr,
    serve: impl Fn(TcpStream) -> F + Send + 'static,
) -> Result<JoinSet<()>>
where
    F: Future<Output = Result<()>> + Send + 'static,
{
    let listener = TcpListener::bind(address).await?;
    let mut listening = JoinSet::new();
    listening.spawn(async move {
        let mut open = JoinSet::new();
        while let Ok((client, _)) = listener.accept().await {
            let served = serve(client);
            open.spawn(async move {
                // An error is the end of the connection, which both sides notice by themselves.
                let _ = served.await;
            });
            while open.try_join_next().is_some() {}
        }
    });
    Ok(listening)
}

/// Whether to go on with a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Then {
    GoOn,
    Cut,
}

async fn pass_on(
    mut client: TcpStream,
    target: (String, u16),
    now: watch::Sender<Now>,
) -> Result<()> {
    let mut server = TcpStream::connect(target).await?;
    for stream in [&client, &server] {
        stream.set_nodelay(true)?;
    }
    let (mut asked, mut answered) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    let mut heard = Heard::default();
    loop {
        let then = tokio::select! {
            count = client.read(&mut asked) => match count? {
                0 => Then::Cut,
                count => ask(&asked[..count], &mut server, &now, &mut heard).await?,
            },
            count = server.read(&mut answered) => match count? {
                0 => Then::Cut,
                count => {
                    delay(&now).await?;
                    client.write_all(&answered[..count]).await?;
                    Then::GoOn
                }
            },
        };
        if then == Then::Cut {
            return Ok(());
        }
    }
}

impl Now {
    fn with(fault: Fault) -> Self {
        let is_taken = false;
        Self { fault, is_taken }
    }

    /// What becomes of the `COMMIT` in this packet, if it is the one that the fault is for. Then it is for
    /// no other.
    fn takes(&mut self, packet: &[u8], heard: &mut Heard) -> Option<Commit> {
        let commit = heard.hears(packet, &self.fault)?;
        if self.is_taken {
            return None;
        }
        self.is_taken = true;
        Some(commit)
    }
}

/// Passes on what the client says.
async fn ask(
    said: &[u8],
    server: &mut TcpStream,
    now: &watch::Sender<Now>,
    heard: &mut Heard,
) -> Result<Then> {
    delay(now).await?;
    let mut lost = None;
    now.send_if_modified(|now| {
        lost = now.takes(said, heard);
        lost.is_some()
    });
    match lost {
        None => {
            server.write_all(said).await?;
            return Ok(Then::GoOn);
        }
        Some(Commit::Lost) => {}
        Some(Commit::Unanswered) => {
            server.write_all(said).await?;
            // Once there is an answer, it is done.
            server.readable().await?;
        }
    }
    // Unless a test has set the next fault by now.
    now.send_if_modified(|now| {
        let was_this = now.is_taken;
        if was_this {
            *now = Now::with(Fault::None);
        }
        was_this
    });
    Ok(Then::Cut)
}

async fn delay(now: &watch::Sender<Now>) -> Result<()> {
    let fault = now.borrow().fault.clone();
    if let Fault::Slow(how) = fault {
        tokio::time::sleep(how).await;
    }
    let mut now = now.subscribe();
    now.wait_for(|now| now.fault != Fault::Silent).await?;
    Ok(())
}
