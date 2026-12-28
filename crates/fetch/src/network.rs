//! The network, as the rest of this crate sees it.

use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};

use futures_util::future::BoxFuture;
use rustix::io::Errno;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, lookup_host};
use zettel_reach::{Own, Reachable};

/// What a connection is to this crate: bytes in both directions.
pub trait Line: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Line for T {}

/// A connection that is open. A test has one that needs no network and no time.
pub type Connection = Box<dyn Line>;

/// What a [`Fetcher`](crate::Fetcher) asks of the network. It decides nothing, and cannot connect to an address that
/// nobody has looked at: a [`Reachable`] is made by the rules alone. A test has a network of its own, in which public
/// addresses lead to this machine.
pub trait Network: std::fmt::Debug + Send + Sync {
    /// All addresses of a name.
    fn look_up<'a>(&'a self, name: &'a str) -> BoxFuture<'a, io::Result<Vec<IpAddr>>>;

    /// Connects to exactly this address.
    fn connect(&self, to: Reachable) -> BoxFuture<'_, io::Result<Connection>>;

    /// The address that this machine would connect from. It says [`Own::Unknown`] if it could not find that out, and
    /// never guesses: nothing is fetched then.
    fn own_address(&self, to: SocketAddr) -> Own;
}

/// The one of this machine.
#[derive(Debug, Clone, Copy)]
pub(crate) struct System;

impl Network for System {
    fn look_up<'a>(&'a self, name: &'a str) -> BoxFuture<'a, io::Result<Vec<IpAddr>>> {
        Box::pin(async move {
            let found = lookup_host((name, 0)).await?;
            Ok(found.map(|address| address.ip()).collect())
        })
    }

    fn connect(&self, to: Reachable) -> BoxFuture<'_, io::Result<Connection>> {
        Box::pin(async move {
            let stream = TcpStream::connect(to.address()).await?;
            Ok(Box::new(stream) as Connection)
        })
    }

    fn own_address(&self, to: SocketAddr) -> Own {
        let any: SocketAddr = if to.is_ipv4() {
            ([0; 4], 0).into()
        } else {
            ([0_u16; 8], 0).into()
        };
        // For UDP this only chooses a way: nothing is sent.
        let chosen = UdpSocket::bind(any).and_then(|socket| {
            socket.connect(to)?;
            socket.local_addr()
        });
        match chosen {
            Ok(own) => Own::Address(own.ip()),
            Err(error) if is_no_way(&error) => Own::NoWay,
            // No socket could be made, or something else that says nothing about the way.
            Err(_) => Own::Unknown,
        }
    }
}

/// Whether the system says that it has no address of this kind, or no route there. A connection would end the same
/// way. Every other error is not an answer.
fn is_no_way(error: &io::Error) -> bool {
    let no_way = [
        Errno::AFNOSUPPORT,
        Errno::NETUNREACH,
        Errno::HOSTUNREACH,
        Errno::ADDRNOTAVAIL,
    ];
    Errno::from_io_error(error).is_some_and(|errno| no_way.contains(&errno))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_system_finds_this_machine() {
        let found = System.look_up("localhost").await.unwrap();
        assert!(found.iter().all(IpAddr::is_loopback), "{found:?}");
        let to = SocketAddr::new([127, 0, 0, 1].into(), 9);
        assert_eq!(System.own_address(to), Own::Address([127, 0, 0, 1].into()));
    }

    /// Only what says that there is no way is read as that. A machine without descriptors left does not know.
    #[test]
    fn an_error_is_no_way_only_if_the_system_says_so() {
        for (errno, expected) in [
            (Errno::NETUNREACH, true),
            (Errno::AFNOSUPPORT, true),
            (Errno::MFILE, false),
            (Errno::NFILE, false),
            (Errno::NOBUFS, false),
            (Errno::ACCESS, false),
        ] {
            assert_eq!(is_no_way(&io::Error::from(errno)), expected, "{errno:?}");
        }
        assert!(!is_no_way(&io::Error::other("something else")));
    }
}
