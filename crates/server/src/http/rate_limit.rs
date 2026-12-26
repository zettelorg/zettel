//! How often one address, or one account, may try something.
//!
//! What is counted is held in memory, so a restart forgets it.

use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use axum::extract::{MatchedPath, Request, State};
use axum::http::Method;
use axum::middleware::Next;
use axum::response::Response;
use zettel_api::{ApiTokenId, EmailAddress, UserId};

use super::Client;
use super::connections::Connections;
use super::shares::{Share, Shares};
use crate::AppState;
use crate::app_error::AppError;

/// How many keys one kind of limit remembers. Whoever can send from many addresses must not fill
/// the memory.
const MAX_KEYS: usize = 10_000;

/// `size` attempts at once, and after that one every `refill`.
#[derive(Debug, Clone, Copy)]
struct Rate {
    size: u32,
    refill: Duration,
}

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

/// How many tools an AI client runs at the same time with one API token.
const CALLS_AT_ONCE: usize = 8;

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
    calls_by_ai: Shares<ApiTokenId>,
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
            calls_by_ai: Shares::default(),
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

    /// Counts a change that an AI client is about to make with this token.
    pub(crate) fn change_by_ai(&self, token: ApiTokenId) -> Result<(), AppError> {
        let taken = self.changes_by_ai.take(&token, Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// The places for the tools that an AI client runs with this token.
    pub(crate) fn calls_by_ai(&self, token: ApiTokenId) -> CallsByAi {
        CallsByAi {
            token,
            open: self.calls_by_ai.clone(),
        }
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

/// What one API token may run at the same time.
#[derive(Debug)]
pub(crate) struct CallsByAi {
    token: ApiTokenId,
    open: Shares<ApiTokenId>,
}

impl CallsByAi {
    /// One more, if there is a place.
    pub(crate) fn take(&self) -> Option<Share<ApiTokenId>> {
        self.open.take(vec![(self.token, CALLS_AT_ONCE)])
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

/// One bucket of attempts per key. An attempt takes one out, and time puts them back.
///
/// Of each bucket only the moment is stored at which it is full again. Every attempt moves it by
/// `refill`, so it also says how many are left.
#[derive(Debug)]
struct Buckets<K> {
    rate: Rate,
    full_at: Mutex<HashMap<K, Instant>>,
}

impl<K: Clone + Eq + Hash> Buckets<K> {
    fn new(rate: Rate) -> Self {
        Self {
            rate,
            full_at: Mutex::default(),
        }
    }

    /// Takes one attempt out, or says how long it is until there is one. That does not get longer
    /// by asking.
    fn take(&self, key: &K, now: Instant) -> Result<(), Duration> {
        let mut buckets = self.lock();
        let full_at = buckets.get(key).map_or(now, |full_at| (*full_at).max(now));
        let missing = full_at.duration_since(now);
        let wait = missing.saturating_sub(self.rate.refill * (self.rate.size - 1));
        if !wait.is_zero() {
            return Err(wait);
        }
        if buckets.len() >= MAX_KEYS && !buckets.contains_key(key) {
            make_room(&mut buckets, now);
        }
        buckets.insert(key.clone(), full_at + self.rate.refill);
        Ok(())
    }

    fn give_back(&self, key: &K) {
        if let Some(full_at) = self.lock().get_mut(key) {
            *full_at -= self.rate.refill;
        }
    }

    /// Nothing that holds the lock can leave the map half changed, so a panic does not spoil it.
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<K, Instant>> {
        self.full_at.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Forgets every bucket that is full, or else the fullest one: whoever has tried most often is
/// remembered longest.
fn make_room<K: Clone + Eq + Hash>(buckets: &mut HashMap<K, Instant>, now: Instant) {
    buckets.retain(|_, full_at| *full_at > now);
    if buckets.len() < MAX_KEYS {
        return;
    }
    let fullest = buckets.iter().min_by_key(|(_, full_at)| **full_at);
    if let Some(key) = fullest.map(|(key, _)| key.clone()) {
        buckets.remove(&key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: Rate = Rate {
        size: 3,
        refill: Duration::from_secs(10),
    };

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
    fn after_the_last_attempt_one_comes_back_at_a_time() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        for _ in 0..RATE.size {
            assert_eq!(buckets.take(&"ana", now), Ok(()));
        }
        assert_eq!(buckets.take(&"ana", now), Err(seconds(10)));
        assert_eq!(buckets.take(&"ben", now), Ok(()), "somebody else");
        // Being refused does not make the wait longer.
        assert_eq!(buckets.take(&"ana", now + seconds(4)), Err(seconds(6)));
        assert_eq!(buckets.take(&"ana", now + seconds(10)), Ok(()));
        assert_eq!(buckets.take(&"ana", now + seconds(10)), Err(seconds(10)));
        // A long time later it is full, and not fuller than that.
        let later = now + seconds(1000);
        for _ in 0..RATE.size {
            assert_eq!(buckets.take(&"ana", later), Ok(()));
        }
        assert_eq!(buckets.take(&"ana", later), Err(seconds(10)));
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
    fn a_token_runs_eight_tools_at_the_same_time_and_leaves_the_others_theirs() {
        let limits = Limits::default();
        let (token, other) = (ApiTokenId::generate(), ApiTokenId::generate());
        let mut running: Vec<_> = (0..8)
            .map(|_| limits.calls_by_ai(token).take().unwrap())
            .collect();
        assert!(limits.calls_by_ai(token).take().is_none());
        assert!(limits.calls_by_ai(other).take().is_some());
        running.pop();
        assert!(limits.calls_by_ai(token).take().is_some());
    }

    #[test]
    fn success_never_gives_more_than_a_full_bucket() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        buckets.take(&"ana", now).unwrap();
        for _ in 0..5 {
            buckets.give_back(&"ana");
        }
        for _ in 0..RATE.size {
            assert_eq!(buckets.take(&"ana", now), Ok(()));
        }
        assert_eq!(buckets.take(&"ana", now), Err(seconds(10)));
    }

    #[test]
    fn many_keys_do_not_fill_the_memory_or_free_the_worst() {
        let buckets = Buckets::new(RATE);
        let now = Instant::now();
        for _ in 0..RATE.size {
            buckets.take(&0, now).unwrap();
        }
        for key in 1..MAX_KEYS + 500 {
            assert_eq!(buckets.take(&key, now), Ok(()));
        }
        assert_eq!(buckets.lock().len(), MAX_KEYS);
        assert_eq!(buckets.take(&0, now), Err(seconds(10)), "it was forgotten");
        // Full buckets say nothing, so all of them go.
        buckets.take(&(2 * MAX_KEYS), now + seconds(100)).unwrap();
        assert_eq!(buckets.lock().len(), 1);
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
