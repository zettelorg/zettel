//! The door for the address of a provider, which an admin of the server has entered.
//!
//! It asks the same tables as the door for the addresses of strangers ([`Rules::admit`](crate::Rules::admit)): what
//! an address is ([`Place`]), where clouds give out credentials, where nobody is, and how a name ends that no name
//! of the internet ends like. Four things are different here, on purpose, because who chose the address is
//! different:
//!
//! - **A name of the internet may lead into the network of the server, over `https`.** That is how a provider at
//!   home with a real name is reached, and its certificate says who answers. A link of a member is refused there.
//! - **Any port.** A provider is at `:11434` or `:8443`. A public address of a stranger has its usual port alone.
//! - **No list of the admin.** Entering the address is the permission, so neither [`Allowed`](crate::Allowed) nor
//!   what [`Rules`](crate::Rules) refuses is asked, and neither opens or shuts anything here: not even an entry of
//!   its own opens where clouds give out credentials.
//! - **What comes out is an [`AtProvider`], and no [`Reachable`](crate::Reachable).** Whatever fetches for a
//!   stranger takes a `Reachable`, so nothing that this door has opened can be handed to it: see [`AtProvider`].
//!
//! What is the same: every address that a name has is looked at, one that is not allowed spoils all, and only what
//! comes back is connected to.

use std::net::{IpAddr, SocketAddr};

use url::{Host, Url};

use crate::door::{Scheme, Target};
use crate::{Place, gives_out_credentials, is_nobodys, may_be_public, unwrapped};

/// On which side of the network of the server a provider is, by what its address says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Somebody else's machine, as far as anybody can tell. Only `https` goes there.
    Outside,
    /// A machine in the network of the server, or the server's own. `http` goes there too, and a name of this side
    /// has to lead to addresses of it. What runs there may still pass on what it gets.
    OwnNetwork,
}

/// Why an address is none of a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoProvider {
    /// Not `http` or `https`, or without a name or a number.
    NotAnAddress,
    /// `http` to the outside.
    NeedsHttps,
    /// A number where no provider can be.
    NobodyThere,
}

/// Why the door is shut to what an address turned out to have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shut {
    /// One of them is where no provider can be: where clouds give out credentials, or where nobody is.
    NobodyThere,
    /// One of them is not what was entered: a name of the network of the server has an address that is not of that
    /// network, or a number is another number.
    LeadsElsewhere,
}

/// An address at which the provider is that an admin of the server entered. Only [`Provider::admit`] makes one.
///
/// It is not a [`Reachable`](crate::Reachable), and nothing makes one of it: this door opens this machine and the
/// network of the server on any port, which is what the door for strangers keeps shut. So whatever connects for a
/// stranger cannot be given what was opened for a provider.
///
/// The first of these examples compiles. Each of the others is the first with one line more, so nothing but that
/// line can be what is wrong with it: what the door gives is not a list of `Reachable`, and none of it becomes one.
///
/// ```
/// # use zettel_reach::{AtProvider, Provider, Reachable};
/// # fn connect_for_a_stranger(_: Reachable) {}
/// let door = Provider::read(&"http://box.lan:5432/".parse().unwrap()).unwrap();
/// let open: Vec<AtProvider> = door.admit(&["10.0.0.5".parse().unwrap()]).unwrap();
/// assert_eq!(open[0].address(), "10.0.0.5:5432".parse().unwrap());
/// ```
///
/// ```compile_fail
/// # use zettel_reach::{AtProvider, Provider, Reachable};
/// # fn connect_for_a_stranger(_: Reachable) {}
/// let door = Provider::read(&"http://box.lan:5432/".parse().unwrap()).unwrap();
/// let open: Vec<AtProvider> = door.admit(&["10.0.0.5".parse().unwrap()]).unwrap();
/// assert_eq!(open[0].address(), "10.0.0.5:5432".parse().unwrap());
/// let open: Vec<Reachable> = open;
/// ```
///
/// ```compile_fail
/// # use zettel_reach::{AtProvider, Provider, Reachable};
/// # fn connect_for_a_stranger(_: Reachable) {}
/// let door = Provider::read(&"http://box.lan:5432/".parse().unwrap()).unwrap();
/// let open: Vec<AtProvider> = door.admit(&["10.0.0.5".parse().unwrap()]).unwrap();
/// assert_eq!(open[0].address(), "10.0.0.5:5432".parse().unwrap());
/// connect_for_a_stranger(open[0].into());
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AtProvider(SocketAddr);

impl AtProvider {
    #[must_use]
    pub fn address(self) -> SocketAddr {
        self.0
    }
}

/// The address of a provider, read once: whose it says it is, the port and the scheme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    target: Target,
    side: Side,
}

/// Whether a provider can be at this address at all, which is unwrapped. Never where clouds give out credentials or
/// where nobody is, whoever entered it: an answer from there would be a secret or an accident.
fn is_somebodys(ip: IpAddr) -> bool {
    !gives_out_credentials(ip) && !is_nobodys(ip)
}

/// Whether an address of somebody, which is unwrapped, is on `side`. Everything is outside to whoever is outside.
fn is_on(side: Side, ip: IpAddr) -> bool {
    match (side, Place::of(ip)) {
        (Side::Outside, _) | (Side::OwnNetwork, Place::ThisMachine | Place::Private) => true,
        (Side::OwnNetwork, Place::Public | Place::Elsewhere) => false,
    }
}

/// The side that a number says, which is unwrapped.
fn side_of(ip: IpAddr) -> Result<Side, NoProvider> {
    if !is_somebodys(ip) {
        Err(NoProvider::NobodyThere)
    } else if is_on(Side::OwnNetwork, ip) {
        Ok(Side::OwnNetwork)
    } else {
        Ok(Side::Outside)
    }
}

impl Provider {
    /// Goes by the name or the number in the address alone, and says [`Side::Outside`] if in doubt. A number is
    /// judged here, since nobody is asked for it; what a name leads to is judged by [`Provider::admit`].
    ///
    /// This is the one place that says which schemes a provider has, and that `http` stays in the network of the
    /// server.
    ///
    /// # Errors
    ///
    /// See [`NoProvider`].
    pub fn read(url: &Url) -> Result<Self, NoProvider> {
        let target = Target::read(url).map_err(|_unsuitable| NoProvider::NotAnAddress)?;
        let side = match target.host() {
            Host::Domain(name) if may_be_public(name) => Side::Outside,
            Host::Domain(_) => Side::OwnNetwork,
            Host::Ipv4(ip) => side_of(unwrapped((*ip).into()))?,
            Host::Ipv6(ip) => side_of(unwrapped((*ip).into()))?,
        };
        if side == Side::Outside && target.scheme() == Scheme::Http {
            return Err(NoProvider::NeedsHttps);
        }
        Ok(Self { target, side })
    }

    #[must_use]
    pub fn side(&self) -> Side {
        self.side
    }

    /// The number that was entered, unwrapped, if it was one.
    fn number(&self) -> Option<IpAddr> {
        match self.target.host() {
            Host::Domain(_) => None,
            Host::Ipv4(ip) => Some(unwrapped((*ip).into())),
            Host::Ipv6(ip) => Some(unwrapped((*ip).into())),
        }
    }

    /// Why this address, which is unwrapped, is not one of the provider that was entered.
    fn shut_to(&self, ip: IpAddr) -> Option<Shut> {
        if !is_somebodys(ip) {
            return Some(Shut::NobodyThere);
        }
        let is_it = match self.number() {
            // A number is that number, and was judged when it was read.
            Some(number) => ip == number,
            None => is_on(self.side, ip),
        };
        (!is_it).then_some(Shut::LeadsElsewhere)
    }

    /// The door. `found` is every address that the provider has: what the lookup of its name said, or its number.
    /// They come back as addresses to connect to, all of them or none, each unwrapped and with the port of the
    /// address that was entered. An address that was entered as a number has that number and no other.
    ///
    /// # Errors
    ///
    /// See [`Shut`], for the first of them that this provider cannot be at. Where no provider can be comes before
    /// what only leads elsewhere.
    pub fn admit(&self, found: &[IpAddr]) -> Result<Vec<AtProvider>, Shut> {
        let found: Vec<IpAddr> = found.iter().map(|ip| unwrapped(*ip)).collect();
        // One that is not allowed spoils all: whoever answers for the name decides which there are.
        let shut = found.iter().filter_map(|ip| self.shut_to(*ip));
        if let Some(shut) = shut.min_by_key(|shut| *shut != Shut::NobodyThere) {
            return Err(shut);
        }
        let port = self.target.port();
        let open = found.into_iter().map(|ip| SocketAddr::new(ip, port));
        Ok(open.map(AtProvider).collect())
    }
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
