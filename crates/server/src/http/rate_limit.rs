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
use zettel_api::{EmailAddress, UserId};

use super::Client;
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

/// Whoever shares an address, as far as limits go. A home gets a whole /64 of IPv6, so all of it
/// counts as one. Without an address (a test without a socket) everybody is the same.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Network(Option<IpAddr>);

impl Network {
    fn of(ip: Option<IpAddr>) -> Self {
        Self(ip.map(|ip| match ip.to_canonical() {
            IpAddr::V4(v4) => IpAddr::V4(v4),
            IpAddr::V6(v6) => IpAddr::V6(Ipv6Addr::from_bits(v6.to_bits() >> 64 << 64)),
        }))
    }
}

/// The limits of this server.
#[derive(Debug)]
pub struct Limits {
    links: Buckets<Network>,
    logins: Buckets<Network>,
    accounts: Buckets<(Network, EmailAddress)>,
    own_passwords: Buckets<UserId>,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            links: Buckets::new(PER_ADDRESS),
            logins: Buckets::new(PER_ADDRESS),
            accounts: Buckets::new(PER_PASSWORD),
            own_passwords: Buckets::new(PER_PASSWORD),
        }
    }
}

impl Limits {
    /// Counts an attempt to sign in to the account with this address, whether there is one or not.
    /// The limit is per account and network, so that nobody can lock somebody else out.
    pub(crate) fn login(
        &self,
        ip: Option<IpAddr>,
        email: &EmailAddress,
    ) -> Result<Attempt<'_, (Network, EmailAddress)>, AppError> {
        let network = Network::of(ip);
        self.logins.attempt(network)?;
        self.accounts.attempt((network, email.clone()))
    }

    /// Counts an attempt by somebody who is signed in to prove that they know the password.
    pub(crate) fn own_password(&self, user: UserId) -> Result<Attempt<'_, UserId>, AppError> {
        self.own_passwords.attempt(user)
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
        state.limits().links.attempt(Network::of(client.ip))?;
    }
    Ok(next.run(request).await)
}

/// An attempt that has been counted.
#[derive(Debug)]
pub(crate) struct Attempt<'a, K> {
    buckets: &'a Buckets<K>,
    key: K,
}

impl<K: Clone + Eq + Hash> Attempt<'_, K> {
    /// The password was right, so the attempt does not count.
    pub(crate) fn succeeded(self) {
        self.buckets.give_back(&self.key);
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

    fn attempt(&self, key: K) -> Result<Attempt<'_, K>, AppError> {
        self.take(&key, Instant::now())
            .map_err(|wait| AppError::RateLimited { wait })?;
        Ok(Attempt { buckets: self, key })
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

    fn network(ip: &str) -> Network {
        Network::of(Some(ip.parse().unwrap()))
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
            assert_eq!(limits.links.take(&network("192.0.2.1"), now), Ok(()));
        }
        let refused = limits.links.take(&network("192.0.2.1"), now);
        assert_eq!(refused, Err(seconds(10)));
    }

    #[test]
    fn an_attempt_that_succeeds_does_not_count() {
        let limits = Limits::default();
        let ana = UserId::generate();
        for _ in 0..9 {
            limits.own_password(ana).unwrap();
        }
        for _ in 0..20 {
            limits.own_password(ana).unwrap().succeeded();
        }
        limits.own_password(ana).unwrap();
        let refused = limits.own_password(ana);
        assert!(
            matches!(refused, Err(AppError::RateLimited { wait }) if wait <= seconds(90)),
            "{refused:?}"
        );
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
        assert_eq!(network("::ffff:10.0.0.1"), network("10.0.0.1"));
        assert_ne!(network("10.0.0.1"), network("10.0.0.2"));
        assert_eq!(network("2001:db8:1:2::1"), network("2001:db8:1:2:ffff::9"));
        assert_ne!(network("2001:db8:1:2::1"), network("2001:db8:1:3::1"));
    }

    #[test]
    fn an_account_is_counted_per_network_and_the_network_too() {
        let limits = Limits::default();
        let ip = |last| Some(IpAddr::from([192, 0, 2, last]));
        let email = |n: u32| EmailAddress::try_from(format!("a{n}@example.org")).unwrap();
        for _ in 0..10 {
            limits.login(ip(1), &email(1)).unwrap();
        }
        assert!(limits.login(ip(1), &email(1)).is_err());
        limits.login(ip(2), &email(1)).unwrap();
        // 11 are used, and the refused one counts for the address as well.
        for n in 0..19 {
            limits.login(ip(1), &email(100 + n)).unwrap();
        }
        assert!(limits.login(ip(1), &email(200)).is_err());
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
