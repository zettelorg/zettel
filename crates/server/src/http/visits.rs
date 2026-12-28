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

/// Each that runs asks the database, which has 20 connections for all requests.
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
