//! How often one address, or one account, may try something.
//!
//! What is counted is held in memory, so a restart forgets it.

use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use zettel_api::{ApiTokenId, EmailAddress, UserId};

use super::Client;
use super::buckets::{Buckets, Rate};
use super::callers::Callers;
use super::connections::Connections;
use crate::AppState;
use crate::app_error::AppError;

/// For one address, whatever it tries.
const PER_ADDRESS: Rate = Rate {
    size: 30,
    refill: Duration::from_secs(10),
};

/// For the password of one account.
const PER_PASSWORD: Rate = Rate {
    size: 10,
    refill: Duration::from_secs(90),
};

/// For the requests with one API token. A program that goes on and on must not hold up the others.
const PER_TOKEN: Rate = Rate {
    size: 600,
    refill: Duration::from_millis(50),
};

/// For what an AI client changes with one API token. A person has to be able to see what happens, and to
/// stop it.
const PER_TOKEN_CHANGES: Rate = Rate {
    size: 60,
    refill: Duration::from_secs(10),
};

/// The routes that take a secret from a link, and the one that stores a sign-in that somebody begins
/// at a provider. They share one limit per address. A provider's own calls are not among them: one
/// that ends many sessions at once must not be refused.
const LINK_ROUTES: [(Method, &str); 5] = [
    (Method::POST, "/api/setup"),
    (Method::POST, "/api/auth/password-reset"),
    (Method::POST, "/api/auth/invites/preview"),
    (Method::POST, "/api/auth/invites/accept"),
    (Method::POST, "/api/auth/sso/{provider}/start"),
];

/// The networks that an address counts for: the length of the prefix in bits, and how many times the
/// size of the limit applies.
///
/// A home gets a whole /64 of IPv6, and all of it counts as one. Many get a /56, and an organization a
/// /48, which are 256 and 65,536 of those, so they are limited as well. A wider network gets more
/// attempts at once, because more people share it, but no more over time: otherwise the many networks
/// inside would be worth having. IPv4 has only the address itself.
const PREFIXES: [(u32, u32); 3] = [(64, 1), (56, 2), (48, 4)];

/// Whoever shares an address, as far as limits go. Without an address (a test without a socket) everybody
/// is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Network {
    ip: Option<IpAddr>,
    /// A /64 and a /48 may begin with the same address.
    prefix: u32,
}

impl Network {
    /// Every network around `ip` that has a limit, the narrowest first, and how many times the size of
    /// the limit applies. IPv4 has only the first.
    pub(super) fn around(ip: Option<IpAddr>) -> impl Iterator<Item = (u32, Self)> {
        let ip = ip.map(|ip| ip.to_canonical());
        let count = if ip.is_some_and(|ip| ip.is_ipv6()) {
            PREFIXES.len()
        } else {
            1
        };
        PREFIXES
            .into_iter()
            .take(count)
            .map(move |(prefix, times)| {
                let ip = ip.map(|ip| match ip {
                    IpAddr::V4(v4) => IpAddr::V4(v4),
                    IpAddr::V6(v6) => {
                        let bits = v6.to_bits() & (u128::MAX << (128 - prefix));
                        IpAddr::V6(Ipv6Addr::from_bits(bits))
                    }
                });
                (times, Self { ip, prefix })
            })
    }
}

/// The limits of this server.
#[derive(Debug)]
pub struct Limits {
    links: PerNetwork<()>,
    logins: PerNetwork<()>,
    accounts: PerNetwork<EmailAddress>,
    own_passwords: Buckets<UserId>,
    tokens: Buckets<ApiTokenId>,
    changes_by_ai: Buckets<ApiTokenId>,
    pub(super) callers: Callers,
    connections: Connections,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            links: PerNetwork::new(PER_ADDRESS),
            logins: PerNetwork::new(PER_ADDRESS),
            accounts: PerNetwork::new(PER_PASSWORD),
            own_passwords: Buckets::new(PER_PASSWORD),
            tokens: Buckets::new(PER_TOKEN),
            changes_by_ai: Buckets::new(PER_TOKEN_CHANGES),
            callers: Callers::default(),
            connections: Connections::default(),
        }
    }
}

impl Limits {
    /// The places for open connections.
    #[must_use]
    pub fn connections(&self) -> &Connections {
        &self.connections
    }

    /// Counts an attempt to sign in to the account with this address, whether there is one or not.
    ///
    /// The limit is per account and network. There is none for the account alone: anybody could lock
    /// somebody else out with it.
    pub(crate) fn login(
        &self,
        ip: Option<IpAddr>,
        email: &EmailAddress,
    ) -> Result<Attempt<'_, (Network, EmailAddress)>, AppError> {
        let now = Instant::now();
        self.logins.attempt(ip, &(), now)?;
        self.accounts.attempt(ip, email, now)
    }

    /// Counts a request with an API token that is valid.
    pub(crate) fn token(&self, token: ApiTokenId) -> Result<(), AppError> {
        let taken = self.tokens.take(&token, Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// Leaves this token without a request for a minute, however slow a test is.
    #[cfg(test)]
    pub(super) fn exhaust(&self, token: ApiTokenId) {
        let in_a_minute = Instant::now() + Duration::from_secs(60);
        let full_at = in_a_minute + PER_TOKEN.refill * PER_TOKEN.size;
        self.tokens.lock().insert(token, full_at);
    }

    /// When this token will have all of its requests again. Each one moves it by the same.
    #[cfg(test)]
    pub(super) fn token_is_full_at(&self, token: ApiTokenId) -> Option<Instant> {
        self.tokens.lock().get(&token).copied()
    }

    /// Counts a change that an AI client is about to make with this token.
    pub(crate) fn change_by_ai(&self, token: ApiTokenId) -> Result<(), AppError> {
        let taken = self.changes_by_ai.take(&token, Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// Counts an attempt by somebody who is signed in to prove that they know the password.
    pub(crate) fn own_password(&self, user: UserId) -> Result<Attempt<'_, UserId>, AppError> {
        let now = Instant::now();
        let taken = self.own_passwords.take(&user, now);
        taken.map_err(|wait| AppError::RateLimited { wait })?;
        Ok(Attempt {
            counted: vec![(&self.own_passwords, user)],
        })
    }
}

/// Counts requests with a secret from a link, before anything looks at the secret.
pub(crate) async fn limit_links(
    State(state): State<AppState>,
    client: Client,
    request: Request,
    next: Next,
) -> Result<Response, AppError> {
    let route = request.extensions().get::<MatchedPath>();
    let is_limited = route.is_some_and(|route| {
        LINK_ROUTES
            .iter()
            .any(|(method, path)| method == request.method() && *path == route.as_str())
    });
    if is_limited {
        let links = &state.limits().links;
        links.attempt(client.ip, &(), Instant::now())?;
    }
    Ok(next.run(request).await)
}

/// An attempt that has been counted, in every bucket that it counts for.
#[derive(Debug)]
pub(crate) struct Attempt<'a, K> {
    counted: Vec<(&'a Buckets<K>, K)>,
}

impl<K: Clone + Eq + Hash> Attempt<'_, K> {
    /// The password was right, or was never looked at.
    pub(crate) fn does_not_count(self) {
        for (buckets, key) in self.counted {
            buckets.give_back(&key);
        }
    }
}

/// One limit for each of the [`PREFIXES`] of an address, together with something else, such as an
/// account.
#[derive(Debug)]
struct PerNetwork<K> {
    buckets: [Buckets<(Network, K)>; PREFIXES.len()],
}

impl<K: Clone + Eq + Hash> PerNetwork<K> {
    fn new(rate: Rate) -> Self {
        Self {
            buckets: PREFIXES.map(|(_, times)| {
                Buckets::new(Rate {
                    size: rate.size * times,
                    ..rate
                })
            }),
        }
    }

    /// Counts an attempt for every network that `ip` is in, the narrowest first, or for none of them if
    /// one has no attempt left. So somebody who goes on trying uses up nothing of their neighbours.
    fn attempt(
        &self,
        ip: Option<IpAddr>,
        key: &K,
        now: Instant,
    ) -> Result<Attempt<'_, (Network, K)>, AppError> {
        let mut attempt = Attempt {
            counted: Vec::with_capacity(PREFIXES.len()),
        };
        for ((_, network), buckets) in Network::around(ip).zip(&self.buckets) {
            let key = (network, key.clone());
            if let Err(wait) = buckets.take(&key, now) {
                attempt.does_not_count();
                return Err(AppError::RateLimited { wait });
            }
            attempt.counted.push((buckets, key));
        }
        Ok(attempt)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    fn ip(ip: &str) -> Option<IpAddr> {
        Some(ip.parse().unwrap())
    }

    /// How long `limit` makes `address` wait now. An attempt that it lets through is counted.
    fn wait(limit: &PerNetwork<()>, address: &str, now: Instant) -> Option<Duration> {
        match limit.attempt(ip(address), &(), now) {
            Ok(_counted) => None,
            Err(AppError::RateLimited { wait }) => Some(wait),
            Err(other) => panic!("{other}"),
        }
    }

    #[test]
    fn the_31st_attempt_of_an_address_has_to_wait_ten_seconds() {
        let limits = Limits::default();
        let now = Instant::now();
        for _ in 0..30 {
            assert_eq!(wait(&limits.links, "192.0.2.1", now), None);
        }
        assert_eq!(wait(&limits.links, "192.0.2.1", now), Some(seconds(10)));
        assert_eq!(wait(&limits.links, "192.0.2.2", now), None);
    }

    #[test]
    fn an_attempt_that_succeeds_does_not_count() {
        let limits = Limits::default();
        let ana = UserId::generate();
        for _ in 0..9 {
            limits.own_password(ana).unwrap();
        }
        for _ in 0..20 {
            limits.own_password(ana).unwrap().does_not_count();
        }
        limits.own_password(ana).unwrap();
        let refused = limits.own_password(ana);
        assert!(
            matches!(refused, Err(AppError::RateLimited { wait }) if wait <= seconds(90)),
            "{refused:?}"
        );
    }

    #[test]
    fn a_token_has_600_requests_and_60_changes_and_gets_them_back_one_by_one() {
        let limits = Limits::default();
        let (token, other) = (ApiTokenId::generate(), ApiTokenId::generate());
        let now = Instant::now();
        for (buckets, size, wait) in [
            (&limits.tokens, 600, Duration::from_millis(50)),
            (&limits.changes_by_ai, 60, seconds(10)),
        ] {
            for _ in 0..size {
                assert_eq!(buckets.take(&token, now), Ok(()));
            }
            assert_eq!(buckets.take(&token, now), Err(wait));
            assert_eq!(buckets.take(&other, now), Ok(()));
            assert_eq!(buckets.take(&token, now + wait), Ok(()));
            assert_eq!(buckets.take(&token, now + wait), Err(wait));
        }
    }

    #[test]
    fn neighbours_share_an_address() {
        let around = |address| {
            let networks = Network::around(ip(address));
            networks.map(|(_, network)| network).collect::<Vec<_>>()
        };
        assert_eq!(around("::ffff:10.0.0.1"), around("10.0.0.1"));
        assert_ne!(around("10.0.0.1"), around("10.0.0.2"));
        assert_eq!(around("10.0.0.1").len(), 1);
        assert_eq!(Network::around(None).count(), 1);
        let here = around("2001:db8:1:2ff::1");
        for (place, inside, outside) in [
            (0, "2001:db8:1:2ff:ffff::9", "2001:db8:1:2fe::1"),
            (1, "2001:db8:1:200::1", "2001:db8:1:300::1"),
            (2, "2001:db8:1:ffff::1", "2001:db8:2:2ff::1"),
        ] {
            assert_eq!(around(inside)[place], here[place], "{inside}");
            assert_ne!(around(outside)[place], here[place], "{outside}");
        }
        let first = around("2001:db8:1::");
        assert!(first[0] != first[1] && first[1] != first[2], "{first:?}");
    }

    /// Whoever has many /64 must not get the attempts of each.
    #[test]
    fn a_wide_network_has_a_limit_of_its_own() {
        let now = Instant::now();
        for (networks, expected) in [
            // In one /56, in one /48, and all over a /32.
            (
                (0..256)
                    .map(|n| format!("2001:db8:1:{n:x}::1"))
                    .collect::<Vec<_>>(),
                60,
            ),
            (
                (0..256).map(|n| format!("2001:db8:1:{n:x}00::1")).collect(),
                120,
            ),
            (
                (0..256).map(|n| format!("2001:db8:{n:x}::1")).collect(),
                7680,
            ),
        ] {
            let limits = Limits::default();
            let mut let_through = 0;
            for _ in 0..40 {
                for address in &networks {
                    let_through += u32::from(wait(&limits.logins, address, now).is_none());
                }
            }
            assert_eq!(let_through, expected);
            if expected < 7680 {
                // One comes back every 10 seconds, however wide the network is.
                let first = &networks[0];
                let later = now + seconds(10);
                assert_eq!(wait(&limits.logins, first, later), None);
                assert_eq!(wait(&limits.logins, first, later), Some(seconds(10)));
            }
        }
    }

    #[test]
    fn whoever_goes_on_trying_uses_up_nothing_of_the_neighbours() {
        let limits = Limits::default();
        let now = Instant::now();
        for _ in 0..500 {
            wait(&limits.links, "2001:db8:1:1::1", now);
        }
        for _ in 0..30 {
            assert_eq!(wait(&limits.links, "2001:db8:1:2::1", now), None);
        }
    }

    #[test]
    fn an_account_is_counted_per_network_and_the_network_too() {
        let limits = Limits::default();
        let email = |n: u32| EmailAddress::try_from(format!("a{n}@example.org")).unwrap();
        let tries = |address: &str, account| limits.login(ip(address), &email(account)).is_ok();
        for _ in 0..10 {
            assert!(tries("192.0.2.1", 1));
        }
        assert!(!tries("192.0.2.1", 1));
        assert!(tries("192.0.2.2", 1));
        // 11 are used, and the refused one counts for the address as well.
        for n in 0..19 {
            assert!(tries("192.0.2.1", 100 + n));
        }
        assert!(!tries("192.0.2.1", 200));

        // One account from many networks: 20 attempts in a /56, and 40 in a /48.
        let in_56 = |n: u32| format!("2001:db8:1:{n:x}::1");
        let in_48 = |n: u32| format!("2001:db8:2:{n:x}00::1");
        let let_through = |address: fn(u32) -> String| {
            let through = (0..100).filter(|n| tries(&address(*n), 1));
            through.count()
        };
        assert_eq!(let_through(in_56), 20);
        assert_eq!(let_through(in_48), 40);
    }

    /// The paths are written down twice, here and at the handlers.
    #[test]
    fn every_limited_route_exists() {
        let document = serde_json::to_value(crate::document()).unwrap();
        for (method, path) in LINK_ROUTES {
            let method = method.as_str().to_lowercase();
            assert!(document["paths"][path][method].is_object(), "{path}");
        }
    }
}
