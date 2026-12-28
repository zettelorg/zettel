//! How much visitors with public links may ask for. They have no account that it could count for, so it counts for
//! their address, and all of them together have their own places: however many come, whoever is signed in does not
//! wait for them.

use std::net::IpAddr;
use std::time::{Duration, Instant};

use super::Limits;
use super::buckets::Rate;
use super::fair::{FairLine, Place, Size};
pub(crate) use super::rate_limit::Network;
use super::rate_limit::PerNetwork;
use super::turns::Room;
use crate::app_error::AppError;

/// What one visitor has at most of something that visitors can keep from each other: the room for pages that are on
/// their way, and the places for files. It is a sixteenth for one IPv4 address or one /64 of IPv6, a twelfth for the /56
/// around that and an eighth for the /48, which are what a provider gives to one customer. So eight customers have to
/// come together to have all of it, and one with a /56 leaves something for the others in the same /48.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Parts {
    nearest: usize,
    wider: [usize; 2],
}

impl Parts {
    /// Of so much for all visitors. Nothing else makes them.
    pub(crate) const fn of(all: usize) -> Self {
        Self {
            nearest: all / 16,
            wider: [all / 12, all / 8],
        }
    }

    /// For one IPv4 address, or one /64.
    pub(crate) const fn nearest(self) -> usize {
        self.nearest
    }

    /// For the /56 and for the /48, which [`Network::and_around`] has after the nearest.
    pub(crate) const fn wider(self) -> [usize; 2] {
        self.wider
    }

    /// The networks that `network` counts for, each with what it has at most, the narrowest first.
    pub(crate) fn around(self, network: Network) -> impl Iterator<Item = (Network, usize)> {
        let [of_56, of_48] = self.wider;
        network.and_around().zip([self.nearest, of_56, of_48])
    }
}

/// Each that runs asks the database, which has 20 connections for all requests. These are no [`Parts`]: nobody keeps a
/// turn by not reading, and six places have no sixteenth.
const AT_ONCE: Size = Size {
    in_all: Room {
        running: 6,
        waiting: 200,
    },
    for_each: Room {
        running: 3,
        waiting: 128,
    },
    // A /56 and a /48: somebody has 65,536 networks as easily as one.
    around: &[3, 4],
    // Many open the same page when somebody sends its link around.
    crowd: 300,
};

/// How long one waits for its turn.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(Debug)]
pub(super) struct Visits {
    rate: PerNetwork<()>,
    line: FairLine<Network>,
}

impl Visits {
    pub(super) fn new(rate: Rate) -> Self {
        Self {
            rate: PerNetwork::new(rate),
            line: FairLine::new(AT_ONCE),
        }
    }
}

/// The turn of a visitor, until it is dropped.
#[derive(Debug)]
pub(crate) struct Visit {
    /// Whom it counts for.
    pub(crate) network: Network,
    _place: Place<Network>,
}

impl Limits {
    /// Counts a request with a public link, before anything looks at the secret, and waits for its turn.
    ///
    /// # Errors
    ///
    /// `rate_limited` for an address that asks too often, or that has too much waiting.
    pub(crate) async fn visit(&self, ip: Option<IpAddr>) -> Result<Visit, AppError> {
        self.visits.rate.attempt(ip, &(), Instant::now())?;
        let network = Network::nearest(ip);
        let place = self.visits.line.turn(network, PATIENCE).await?;
        Ok(Visit {
            network,
            _place: place,
        })
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::*;

    fn address(last: u8) -> Option<IpAddr> {
        Some(IpAddr::V4(Ipv4Addr::new(192, 0, 2, last)))
    }

    /// The shares are in the order of the networks, and none of either is left over.
    #[test]
    fn every_network_around_an_address_has_its_share() {
        let shares = Parts::of(48);
        let of_ipv6 = Network::nearest(Some("2001:db8:1:2ff::1".parse().unwrap()));
        let (counted, most): (Vec<Network>, Vec<usize>) = shares.around(of_ipv6).unzip();
        assert_eq!(counted, of_ipv6.and_around().collect::<Vec<_>>());
        assert_eq!(most, [3, 4, 6]);
        assert_eq!(most.len(), 1 + shares.wider.len());
        // An IPv4 address is a network by itself.
        let alone: Vec<_> = shares.around(Network::nearest(address(1))).collect();
        assert_eq!(alone, [(Network::nearest(address(1)), 3)]);
    }

    /// One who keeps all that they get leaves places for others, and one who asks too often is alone with that.
    #[tokio::test(start_paused = true)]
    async fn one_visitor_does_not_hold_up_another() {
        let limits = Limits::default();
        let (greedy, other) = (address(1), address(2));
        let mut kept = Vec::new();
        for _ in 0..AT_ONCE.for_each.running {
            kept.push(limits.visit(greedy).await.unwrap());
        }
        assert!(limits.visit(greedy).await.is_err(), "it did not wait");
        let turn = tokio::time::timeout(Duration::from_millis(1), limits.visit(other));
        drop(turn.await.expect("somebody else had to wait").unwrap());
        drop(kept);
        let mut refused = false;
        for _ in 0..1000 {
            refused |= limits.visit(greedy).await.is_err();
        }
        assert!(refused, "nobody counts how often somebody asks");
        limits.visit(other).await.unwrap();
    }
}
