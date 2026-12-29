//! The one door to an address that somebody else has chosen.
//!
//! Whoever wants to connect reads the address into a [`Target`], asks [`Rules::find`] where it is, and shows every
//! address that it turned out to have to [`Rules::admit`]. Only that makes a [`Reachable`], and a connection goes to
//! nothing else: there is no name in it that could be looked up a second time. An address that a site sends on to is
//! a new [`Target`], and comes through here like the first.

use std::net::{IpAddr, SocketAddr};

use url::{Host, Url};

use crate::allowed::{Allowed, Verdict};
use crate::range::Range;
use crate::{inside, unwrapped};

/// What of the internet is reached.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Schemes {
    #[default]
    OnlyHttps,
    /// `http` as well. Whoever is on the way can then read and change what comes.
    HttpToo,
}

/// Where this server goes. By default only to what is public, by `https`.
#[derive(Debug, Clone, Default)]
pub struct Rules {
    schemes: Schemes,
    allowed: Allowed,
    /// Never, whatever else is said.
    refused: Vec<Range>,
}

/// Why an address is not gone to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Refusal {
    /// It is, or leads, where this server does not go.
    #[error("the address is not allowed")]
    NotAllowed,
    /// Not `http` or `https`, `http` where only `https` is allowed, or an unusual port.
    #[error("the scheme or the port is not allowed")]
    Unsuitable,
    /// This machine could not say which address it would connect from, so nobody knows whether the address is its
    /// own. That says nothing about the address or about who asked.
    #[error("whose the address is could not be found out")]
    Unknown,
}

/// The address that this machine would connect from, to an address that the rules are asked about. An address that
/// is the server's own is opened by itself alone, and one beside the server's is not public to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Own {
    Address(IpAddr),
    /// There is no way there: this machine has no address of that kind, or no route. Nothing can connect there.
    NoWay,
    /// It could not be found out. Nothing is opened then.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scheme {
    Http,
    Https,
}

/// What the way to an address has been like, from the first one on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Trail {
    /// It is the first address, or all before it were `http`.
    #[default]
    Plain,
    /// One before it was `https`. From `http` in public on, somebody on the way could say what is there.
    Encrypted,
}

impl Trail {
    /// The same after `target`.
    #[must_use]
    pub fn after(self, target: &Target) -> Self {
        match (self, target.scheme) {
            (Self::Encrypted, _) | (Self::Plain, Scheme::Https) => Self::Encrypted,
            (Self::Plain, Scheme::Http) => Self::Plain,
        }
    }
}

/// An address as a link has it, read once: whose it is by a name or a number, the port and the scheme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    host: Host<String>,
    port: u16,
    scheme: Scheme,
}

impl Target {
    /// # Errors
    ///
    /// [`Refusal::Unsuitable`] for all but `http` and `https`.
    pub fn read(url: &Url) -> Result<Self, Refusal> {
        let scheme = match url.scheme() {
            "https" => Scheme::Https,
            "http" => Scheme::Http,
            _ => return Err(Refusal::Unsuitable),
        };
        let host = url.host().ok_or(Refusal::Unsuitable)?.to_owned();
        let port = url.port_or_known_default().ok_or(Refusal::Unsuitable)?;
        Ok(Self { host, port, scheme })
    }

    #[must_use]
    pub fn host(&self) -> &Host<String> {
        &self.host
    }

    #[must_use]
    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    fn name(&self) -> Option<&str> {
        match &self.host {
            Host::Domain(name) => Some(name),
            Host::Ipv4(_) | Host::Ipv6(_) => None,
        }
    }
}

/// How to find out where a [`Target`] is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Whereabouts {
    /// The address says it.
    Known(IpAddr),
    /// Ask for the addresses of this name, written exactly so.
    Ask(String),
}

/// An address that this server may connect to for a stranger. Only [`Rules::admit`] makes one, after it has looked at
/// it. Nothing else does: not the door for providers, whose [`AtProvider`](crate::AtProvider) is another type, and
/// nobody outside of this file. The first of these two examples compiles, so nothing but who may call it can be what
/// is wrong with the second.
///
/// ```
/// let _ = zettel_reach::Reachable::address;
/// ```
///
/// ```compile_fail
/// let _ = zettel_reach::Reachable::looked_at;
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Reachable(SocketAddr);

impl Reachable {
    /// For [`Rules::admit`] alone.
    fn looked_at(to: SocketAddr) -> Self {
        Self(to)
    }

    #[must_use]
    pub fn address(self) -> SocketAddr {
        self.0
    }
}

impl Rules {
    /// `refused` wins over `allowed`.
    #[must_use]
    pub fn new(schemes: Schemes, allowed: Allowed, refused: Vec<Range>) -> Self {
        Self {
            schemes,
            allowed,
            refused,
        }
    }

    #[must_use]
    pub fn schemes(&self) -> Schemes {
        self.schemes
    }

    /// What the admin has opened beside what is public.
    #[must_use]
    pub fn allowed(&self) -> &Allowed {
        &self.allowed
    }

    #[must_use]
    pub fn refused(&self) -> &[Range] {
        &self.refused
    }

    /// How to find the addresses of `target`.
    ///
    /// # Errors
    ///
    /// [`Refusal::NotAllowed`] for a name that nobody is to be asked about: one of the server's own network that the
    /// list does not open.
    pub fn find(&self, target: &Target) -> Result<Whereabouts, Refusal> {
        match &target.host {
            Host::Ipv4(ip) => Ok(Whereabouts::Known((*ip).into())),
            Host::Ipv6(ip) => Ok(Whereabouts::Known((*ip).into())),
            Host::Domain(name) => {
                let name = self.allowed.lookup(name);
                name.map(Whereabouts::Ask).ok_or(Refusal::NotAllowed)
            }
        }
    }

    /// The door. `found` is every address that `target` has: what the lookup of its name said, or its number. They
    /// come back as addresses to connect to, all of them or none. `own` says which address this machine would
    /// connect from.
    ///
    /// Every address is judged [`unwrapped`], and that is what comes back: `::ffff:10.0.0.5` is `10.0.0.5` here, for
    /// the list, for the ports and for the connection.
    ///
    /// # Errors
    ///
    /// [`Refusal::NotAllowed`] if one of them is not allowed, [`Refusal::Unsuitable`] if the scheme or the port
    /// is not right for whose they are, and [`Refusal::Unknown`] if `own` could not say for one of them.
    pub fn admit(
        &self,
        target: &Target,
        trail: Trail,
        found: &[IpAddr],
        own: &dyn Fn(SocketAddr) -> Own,
    ) -> Result<Vec<Reachable>, Refusal> {
        let found = found.iter().map(|ip| unwrapped(*ip));
        let found: Vec<SocketAddr> = found.map(|ip| SocketAddr::new(ip, target.port)).collect();
        let mut verdicts = Vec::new();
        for to in &found {
            let own = match own(*to) {
                Own::Address(own) => Some(unwrapped(own)),
                Own::NoWay => None,
                Own::Unknown => return Err(Refusal::Unknown),
            };
            verdicts.push(self.judge(*to, target, own));
        }
        // One that is not allowed spoils all: whoever answers for the name decides which there are.
        let Some(verdict) = verdicts.into_iter().min() else {
            return Ok(Vec::new());
        };
        self.check(target, verdict, trail)?;
        Ok(found.into_iter().map(Reachable::looked_at).collect())
    }

    /// What may be done at `to`, which is unwrapped. An address of IPv6 that holds one of IPv4, as a network takes
    /// it out again, is at most what that one is: no entry opens through it what the rules of IPv4 keep shut, and
    /// nothing public is fetched through it in a way that it would not be by its own number.
    fn judge(&self, to: SocketAddr, target: &Target, own: Option<IpAddr>) -> Verdict {
        let held = inside(to.ip());
        let is_refused = |range: &Range| held.iter().any(|ip| range.contains(*ip));
        if self.refused.iter().any(is_refused) {
            return Verdict::Refused;
        }
        let each = held.into_iter().map(|ip| {
            let at = SocketAddr::new(ip, to.port());
            self.allowed.judge(at, target.name(), own)
        });
        each.min().unwrap_or(Verdict::Refused)
    }

    /// Whether the scheme and the port are right for whom the target belongs to.
    fn check(&self, target: &Target, verdict: Verdict, trail: Trail) -> Result<(), Refusal> {
        let is_right = match (verdict, target.scheme) {
            (Verdict::Refused, _) => return Err(Refusal::NotAllowed),
            (Verdict::OtherPort, _) => false,
            // The list has said which ports.
            (Verdict::Opened, _) => true,
            (Verdict::Public, Scheme::Https) => target.port == 443,
            (Verdict::Public, Scheme::Http) => {
                self.schemes == Schemes::HttpToo && target.port == 80 && trail == Trail::Plain
            }
        };
        if is_right {
            Ok(())
        } else {
            Err(Refusal::Unsuitable)
        }
    }
}

#[cfg(test)]
#[path = "door_tests.rs"]
mod tests;
