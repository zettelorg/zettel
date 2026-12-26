//! A network that fails on demand: it stands between two programs and passes on what they say.

use std::net::SocketAddr;
use std::time::Duration;

use anyhow::{Context as _, Result};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::task::JoinSet;

use crate::port::free_address;

/// What is wrong with the network.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    None,
    /// Everything takes this much longer, in both directions.
    Slow(Duration),
    /// Nothing arrives any more, and nobody is told.
    Silent,
    /// The next answer ends after this many bytes, and the connection with it. Then all is well again.
    CutAnswer(usize),
    /// The next `COMMIT` that is sent to Postgres is lost, and the connection with it. Then all is well
    /// again.
    CommitLost,
    /// The same after Postgres has done it: only its answer is lost.
    CommitUnanswered,
}

/// Passes on every connection to `target`. When it is dropped, all of them end.
#[derive(Debug)]
pub struct Wire {
    address: SocketAddr,
    target: (String, u16),
    fault: watch::Sender<Fault>,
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
            fault: watch::Sender::new(Fault::None),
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
        self.fault.send_replace(fault);
    }

    /// Waits until a fault that happens once has happened.
    ///
    /// # Errors
    ///
    /// Fails if it does not.
    pub async fn has_failed(&self) -> Result<()> {
        let mut fault = self.fault.subscribe();
        let over = fault.wait_for(|fault| *fault == Fault::None);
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
        let listener = TcpListener::bind(self.address).await?;
        let (target, fault) = (self.target.clone(), self.fault.clone());
        self.connections.spawn(async move {
            let mut open = JoinSet::new();
            while let Ok((client, _)) = listener.accept().await {
                let (target, fault) = (target.clone(), fault.clone());
                open.spawn(async move {
                    // An error is the end of the connection, which both sides notice by themselves.
                    let _ = pass_on(client, target, fault).await;
                });
                while open.try_join_next().is_some() {}
            }
        });
        Ok(())
    }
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
    fault: watch::Sender<Fault>,
) -> Result<()> {
    let mut server = TcpStream::connect(target).await?;
    for stream in [&client, &server] {
        stream.set_nodelay(true)?;
    }
    let (mut asked, mut answered) = (vec![0; 64 * 1024], vec![0; 64 * 1024]);
    loop {
        let then = tokio::select! {
            count = client.read(&mut asked) => match count? {
                0 => Then::Cut,
                count => ask(&asked[..count], &mut server, &fault).await?,
            },
            count = server.read(&mut answered) => match count? {
                0 => Then::Cut,
                count => answer(&answered[..count], &mut client, &fault).await?,
            },
        };
        if then == Then::Cut {
            return Ok(());
        }
    }
}

/// Passes on what the client says.
async fn ask(said: &[u8], server: &mut TcpStream, fault: &watch::Sender<Fault>) -> Result<Then> {
    delay(fault).await?;
    let current = *fault.borrow();
    let is_commit = said.windows(6).any(|word| word == b"COMMIT");
    match current {
        Fault::CommitLost if is_commit => {}
        Fault::CommitUnanswered if is_commit => {
            server.write_all(said).await?;
            // Once there is an answer, it is done.
            server.readable().await?;
        }
        Fault::None
        | Fault::Slow(_)
        | Fault::Silent
        | Fault::CutAnswer(_)
        | Fault::CommitLost
        | Fault::CommitUnanswered => {
            server.write_all(said).await?;
            return Ok(Then::GoOn);
        }
    }
    fault.send_replace(Fault::None);
    Ok(Then::Cut)
}

/// Passes on what the server says.
async fn answer(said: &[u8], client: &mut TcpStream, fault: &watch::Sender<Fault>) -> Result<Then> {
    delay(fault).await?;
    let current = *fault.borrow();
    if let Fault::CutAnswer(after) = current {
        client.write_all(&said[..after.min(said.len())]).await?;
        fault.send_replace(Fault::None);
        return Ok(Then::Cut);
    }
    client.write_all(said).await?;
    Ok(Then::GoOn)
}

async fn delay(fault: &watch::Sender<Fault>) -> Result<()> {
    let current = *fault.borrow();
    if let Fault::Slow(how) = current {
        tokio::time::sleep(how).await;
    }
    let mut fault = fault.subscribe();
    fault.wait_for(|fault| *fault != Fault::Silent).await?;
    Ok(())
}
