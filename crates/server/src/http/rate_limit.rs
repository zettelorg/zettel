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
use super::callers::{Callers, ProviderTurn};
use super::connections::Connections;
use super::fair::Key;
use super::visits::Visits;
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

/// For changes of who may do what, by one account. Each has everybody in the workspace looked up who has a page
/// open, and what they type waits for that.
const PER_SHARER: Rate = Rate {
    size: 60,
    refill: Duration::from_millis(500),
};

/// For making workspaces, by one account. A request that is refused counts too, or somebody could try out which
/// workspaces there are by their addresses.
const PER_MAKER: Rate = Rate {
    size: 5,
    refill: Duration::from_secs(30),
};

/// For previews of links that one account asks for. The server calls some other site for each.
const PER_ASKER_FOR_PREVIEWS: Rate = Rate {
    size: 60,
    refill: Duration::from_secs(60),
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

/// For visitors with public links at one address. A page is a few requests and its pictures.
const PER_VISITORS: Rate = Rate {
    size: 600,
    refill: Duration::from_millis(50),
};

/// For what the sign-in provider sends by itself about people and groups. authentik sends one request for each person
/// when it makes its list, and comes back later when it is told to.
const PER_PROVIDER: Rate = Rate {
    size: 2000,
    refill: Duration::from_millis(20),
};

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
    /// The network of so many bits around `ip`. Nothing else makes one, so two ways to write an address are one network
    /// everywhere: an IPv4 address inside IPv6 (`::ffff:192.0.2.1`) is the IPv4 address, and an IPv4 address is a network
    /// by itself, however many bits are asked for. The other ways to put an IPv4 address into an IPv6 one, such as 6to4,
    /// are left as they are: each gives one /48 at most, which counts as one.
    fn of(ip: Option<IpAddr>, prefix: u32) -> Self {
        let ip = ip.map(|ip| match ip.to_canonical() {
            IpAddr::V4(v4) => IpAddr::V4(v4),
            IpAddr::V6(v6) => {
                let bits = v6.to_bits() & (u128::MAX << (128 - prefix));
                IpAddr::V6(Ipv6Addr::from_bits(bits))
            }
        });
        Self { ip, prefix }
    }

    /// The narrowest network around `ip`: whoever is one person, as far as can be known.
    pub(crate) fn nearest(ip: Option<IpAddr>) -> Self {
        Self::of(ip, PREFIXES[0].0)
    }

    /// It and the wider ones around it, the narrowest first. IPv4 has only itself.
    pub(crate) fn and_around(self) -> impl Iterator<Item = Self> {
        Self::around(self.ip).map(|(_, network)| network)
    }

    /// Every network around `ip` that has a limit, the narrowest first, and how many times the size of
    /// the limit applies. IPv4 has only the first.
    pub(super) fn around(ip: Option<IpAddr>) -> impl Iterator<Item = (u32, Self)> {
        // The wider ones are around the narrowest, which has settled what kind of address it is.
        let Self { ip, .. } = Self::nearest(ip);
        let count = if ip.is_some_and(|ip| ip.is_ipv6()) {
            PREFIXES.len()
        } else {
            1
        };
        let prefixes = PREFIXES.into_iter().take(count);
        prefixes.map(move |(prefix, times)| (times, Self::of(ip, prefix)))
    }
}

impl Key for Network {
    fn around(self) -> impl Iterator<Item = Self> {
        self.and_around()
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
    sharing: Buckets<UserId>,
    new_workspaces: Buckets<UserId>,
    previews: Buckets<UserId>,
    pub(super) visits: Visits,
    pub(super) callers: Callers,
    connections: Connections,
    /// Apart, or every task that makes a server would be larger.
    provider: Box<OfProvider>,
}

/// For what comes to the address of the sign-in provider's list.
#[derive(Debug)]
struct OfProvider {
    itself: Buckets<()>,
    /// Whoever says that they are the provider, and is not.
    others: PerNetwork<()>,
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
            sharing: Buckets::new(PER_SHARER),
            new_workspaces: Buckets::new(PER_MAKER),
            previews: Buckets::new(PER_ASKER_FOR_PREVIEWS),
            visits: Visits::new(PER_VISITORS),
            callers: Callers::default(),
            connections: Connections::default(),
            provider: Box::new(OfProvider {
                itself: Buckets::new(PER_PROVIDER),
                others: PerNetwork::new(PER_ADDRESS),
            }),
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

    /// Counts a request of the sign-in provider that came with its secret.
    pub(crate) fn provider(&self) -> Result<(), AppError> {
        let taken = self.provider.itself.take(&(), Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// See [`Callers::provider`].
    pub(crate) async fn provider_turn(&self) -> Result<ProviderTurn, AppError> {
        self.callers.provider().await
    }

    /// See [`Callers::stranger_at`].
    pub(crate) async fn stranger(&self, client: &Client) -> Result<ProviderTurn, AppError> {
        self.callers.stranger_at(client).await
    }

    /// Counts a request like one of the provider, with a wrong secret.
    pub(crate) fn no_provider(&self, ip: Option<IpAddr>) -> Result<(), AppError> {
        self.provider.others.attempt(ip, &(), Instant::now())?;
        Ok(())
    }

    /// Counts a change that an AI client is about to make with this token.
    pub(crate) fn change_by_ai(&self, token: ApiTokenId) -> Result<(), AppError> {
        let taken = self.changes_by_ai.take(&token, Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// Counts a change of who may do what.
    pub(crate) fn share(&self, user: UserId) -> Result<(), AppError> {
        let taken = self.sharing.take(&user, Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// Counts an attempt to make a workspace.
    pub(crate) fn new_workspace(&self, user: UserId) -> Result<(), AppError> {
        let taken = self.new_workspaces.take(&user, Instant::now());
        taken.map_err(|wait| AppError::RateLimited { wait })
    }

    /// Counts the preview of a link that somebody asks for.
    pub(crate) fn preview(&self, user: UserId) -> Result<(), AppError> {
        let taken = self.previews.take(&user, Instant::now());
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
pub(super) struct PerNetwork<K> {
    buckets: [Buckets<(Network, K)>; PREFIXES.len()],
}

impl<K: Clone + Eq + Hash> PerNetwork<K> {
    pub(super) fn new(rate: Rate) -> Self {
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
    pub(super) fn attempt(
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
#[path = "rate_limit_tests.rs"]
mod tests;
