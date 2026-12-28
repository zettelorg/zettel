//! The network, as the rest of this crate sees it.

use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};

use futures_util::future::BoxFuture;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpStream, lookup_host};
use zettel_reach::Reachable;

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

    /// The address that this machine would connect from. `None` if there is no way there.
    fn own_address(&self, to: SocketAddr) -> Option<IpAddr>;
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

    fn own_address(&self, to: SocketAddr) -> Option<IpAddr> {
        let any: SocketAddr = if to.is_ipv4() {
            ([0; 4], 0).into()
        } else {
            ([0_u16; 8], 0).into()
        };
        // For UDP this only chooses a way: nothing is sent.
        let socket = UdpSocket::bind(any).ok()?;
        socket.connect(to).ok()?;
        Some(socket.local_addr().ok()?.ip())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn the_system_finds_this_machine() {
        let found = System.look_up("localhost").await.unwrap();
        assert!(found.iter().all(IpAddr::is_loopback), "{found:?}");
        let to = SocketAddr::new([127, 0, 0, 1].into(), 9);
        assert_eq!(System.own_address(to), Some([127, 0, 0, 1].into()));
    }
}
