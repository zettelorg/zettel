//! How many connections are open. Each costs memory and a file descriptor, and whoever opens one need not
//! send anything.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

use ipnet::IpNet;
use tokio::sync::{AcquireError, OwnedSemaphorePermit, Semaphore};

use super::client_ip::is_trusted;
use super::rate_limit::Network;

/// In all. Many systems let a process have 1024 files open, and the database needs some.
const TOTAL: usize = 800;
/// For one address, or one /64 of IPv6; the networks around that get 2 and 4 times as many, as for other
/// limits. Without this, one client could take all of them.
const SHARE: usize = 150;

/// The places for connections. Clones share them.
#[derive(Debug, Clone)]
pub struct Connections {
    places: Arc<Semaphore>,
    share: usize,
    open: Arc<Mutex<HashMap<Network, usize>>>,
}

impl Default for Connections {
    fn default() -> Self {
        Self::new(TOTAL, SHARE)
    }
}

impl Connections {
    fn new(total: usize, share: usize) -> Self {
        Self {
            places: Arc::new(Semaphore::new(total)),
            share,
            open: Arc::default(),
        }
    }

    /// Waits until there is a place. Ask before accepting a connection: those that have to wait do so in
    /// the operating system, where they cost this process nothing.
    ///
    /// # Errors
    ///
    /// Never: nobody closes the semaphore.
    pub async fn place(&self) -> Result<Place, AcquireError> {
        let permit = Arc::clone(&self.places).acquire_owned().await?;
        Ok(Place { _permit: permit })
    }

    /// Gives the place to `peer`, or `None` if they have their share already. The proxies in `trusted`
    /// have none, because each brings the connections of many people.
    #[must_use]
    pub fn admit(&self, place: Place, peer: IpAddr, trusted: &[IpNet]) -> Option<Connection> {
        let networks: Vec<(u32, Network)> = if is_trusted(peer.to_canonical(), trusted) {
            Vec::new()
        } else {
            Network::around(Some(peer)).collect()
        };
        let mut open = self.open();
        let is_full = networks.iter().any(|(times, network)| {
            let share = self.share.saturating_mul(*times as usize);
            open.get(network).is_some_and(|count| *count >= share)
        });
        if is_full {
            warn_once(peer);
            return None;
        }
        let networks: Vec<Network> = networks.into_iter().map(|(_, network)| network).collect();
        for network in &networks {
            *open.entry(*network).or_default() += 1;
        }
        Some(Connection {
            _place: place,
            networks,
            connections: self.clone(),
        })
    }

    fn open(&self) -> MutexGuard<'_, HashMap<Network, usize>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// A place that nobody has yet.
#[derive(Debug)]
pub struct Place {
    _permit: OwnedSemaphorePermit,
}

/// A connection that counts until this is dropped.
#[derive(Debug)]
pub struct Connection {
    _place: Place,
    networks: Vec<Network>,
    connections: Connections,
}

impl Drop for Connection {
    fn drop(&mut self) {
        let mut open = self.connections.open();
        for network in &self.networks {
            let left = open.get(network).map_or(0, |count| count.saturating_sub(1));
            if left == 0 {
                open.remove(network);
            } else {
                open.insert(*network, left);
            }
        }
    }
}

/// Behind a proxy that is not listed, everyone shares its connections.
fn warn_once(peer: IpAddr) {
    static WARNED: Once = Once::new();
    WARNED.call_once(|| {
        tracing::warn!(
            %peer,
            "refusing more connections from this address. If it is a proxy, add it to \
             ZETTEL_TRUSTED_PROXIES"
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ANA: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 1));
    const BEN: IpAddr = IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 2));

    async fn connect(places: &Connections, peer: IpAddr, trusted: &[IpNet]) -> Option<Connection> {
        let place = places.place().await.unwrap();
        places.admit(place, peer, trusted)
    }

    #[tokio::test]
    async fn one_client_takes_only_its_share_and_gets_it_back() {
        let places = Connections::new(5, 2);
        let first = connect(&places, ANA, &[]).await.unwrap();
        let _second = connect(&places, ANA, &[]).await.unwrap();
        assert!(connect(&places, ANA, &[]).await.is_none());
        assert_eq!(
            places.places.available_permits(),
            3,
            "a refusal costs a place"
        );
        let ben = connect(&places, BEN, &[]).await.unwrap();
        drop(first);
        let _third = connect(&places, ANA, &[]).await.unwrap();
        drop(ben);
        assert_eq!(places.open().len(), 1, "nobody is remembered for nothing");
    }

    /// Whoever has many /64 must not get the share of each.
    #[tokio::test]
    async fn a_wide_network_has_a_share_as_well() {
        let places = Connections::new(1000, 2);
        let mut open = Vec::new();
        for n in 0..200 {
            let address = format!("2001:db8:1:{n:x}00::1").parse().unwrap();
            open.extend(connect(&places, address, &[]).await);
        }
        assert_eq!(open.len(), 8);
        open.clear();
        assert!(places.open().is_empty());
    }

    #[tokio::test]
    async fn a_trusted_proxy_may_take_all_places_and_then_everybody_waits() {
        let places = Connections::new(3, 1);
        let trusted = ["192.0.2.0/30".parse().unwrap()];
        let mut taken = Vec::new();
        for _ in 0..3 {
            taken.push(connect(&places, ANA, &trusted).await.unwrap());
        }
        let wait = std::time::Duration::from_millis(20);
        assert!(tokio::time::timeout(wait, places.place()).await.is_err());
        taken.pop();
        assert!(connect(&places, BEN, &[]).await.is_some());
    }
}
