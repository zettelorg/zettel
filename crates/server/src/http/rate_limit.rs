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
use super::callers::Callers;
use super::connections::Connections;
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
    rehearsals_by_ai: Buckets<ApiTokenId>,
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
            rehearsals_by_ai: Buckets::new(PER_TOKEN_CHANGES),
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

    /// Gives a change back that was made only to find out what it does, and undone. There are as many of these
    /// as of changes, because each takes as long.
    pub(crate) fn was_a_rehearsal(&self, token: ApiTokenId) {
        if self.rehearsals_by_ai.take(&token, Instant::now()).is_ok() {
            self.changes_by_ai.give_back(&token);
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
#[path = "rate_limit_tests.rs"]
mod tests;
