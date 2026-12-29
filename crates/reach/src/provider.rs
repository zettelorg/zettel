//! The door for the address of a provider, which an admin of the server has entered.
//!
//! It asks the same tables as the door for the addresses of strangers ([`Rules::admit`](crate::Rules::admit)): what
//! an address is ([`Place`]), where clouds give out credentials, and how a name ends that no name of the internet
//! ends like. Three things are different here, on purpose, because who chose the address is different:
//!
//! - **A name of the internet may lead into the network of the server, over `https`.** That is how a provider at
//!   home with a real name is reached, and its certificate says who answers. A link of a member is refused there.
//! - **Any port.** A provider is at `:11434` or `:8443`. A public address of a stranger has its usual port alone.
//! - **No list of the admin.** Entering the address is the permission, so [`Allowed`](crate::Allowed) is not asked,
//!   and opens nothing here: not even one entry of its own opens where clouds give out credentials.
//!
//! What is the same: every address that a name has is looked at, one that is not allowed spoils all, and only what
//! comes back as a [`Reachable`] is connected to.

use std::net::{IpAddr, SocketAddr};

use url::{Host, Url};

use crate::door::{Reachable, Refusal, Scheme, Target};
use crate::{Place, gives_out_credentials, is_nobodys, may_be_public, unwrapped};

/// On which side of the network of the server a provider is, by what its address says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    /// Somebody else's machine, as far as anybody can tell. Only `https` goes there.
    Outside,
    /// A machine in the network of the server, or the server's own. `http` goes there too, and a name of this side
    /// has to lead to addresses of it.
    OwnNetwork,
}

/// Why an address is none of a provider.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum NoProvider {
    /// Not `http` or `https`, or without a name or a number.
    #[error("the address is not one of http or https")]
    NotAnAddress,
    /// `http` to the outside.
    #[error("http is only for the network of this server")]
    NeedsHttps,
    /// A number where no provider can be.
    #[error("no provider is at this address")]
    NobodyThere,
}

/// The address of a provider, read once: whose it says it is, the port and the scheme.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    target: Target,
    side: Side,
}

/// Whether a provider on `side` may be at this address, which is unwrapped. Never where clouds give out
/// credentials or where nobody is, whoever entered it: an answer from there would be a secret or an accident.
fn may_be_at(side: Side, ip: IpAddr) -> bool {
    if gives_out_credentials(ip) || is_nobodys(ip) {
        return false;
    }
    match (side, Place::of(ip)) {
        (Side::Outside, _) | (Side::OwnNetwork, Place::ThisMachine | Place::Private) => true,
        (Side::OwnNetwork, Place::Public | Place::Elsewhere) => false,
    }
}

/// The side that a number says, which is unwrapped.
fn side_of(ip: IpAddr) -> Result<Side, NoProvider> {
    if !may_be_at(Side::Outside, ip) {
        Err(NoProvider::NobodyThere)
    } else if may_be_at(Side::OwnNetwork, ip) {
        Ok(Side::OwnNetwork)
    } else {
        Ok(Side::Outside)
    }
}

impl Provider {
    /// Goes by the name or the number in the address alone, and says [`Side::Outside`] if in doubt. A number is
    /// judged here, since nobody is asked for it; what a name leads to is judged by [`Provider::admit`].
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

    /// The door. `found` is every address that the provider has: what the lookup of its name said, or its number.
    /// They come back as addresses to connect to, all of them or none, each unwrapped and with the port of the
    /// address that was entered.
    ///
    /// # Errors
    ///
    /// [`Refusal::NotAllowed`] if a provider of this side may not be at one of them.
    pub fn admit(&self, found: &[IpAddr]) -> Result<Vec<Reachable>, Refusal> {
        let found: Vec<IpAddr> = found.iter().map(|ip| unwrapped(*ip)).collect();
        // One that is not allowed spoils all: whoever answers for the name decides which there are.
        if !found.iter().all(|ip| may_be_at(self.side, *ip)) {
            return Err(Refusal::NotAllowed);
        }
        let port = self.target.port();
        let open = found.into_iter().map(|ip| SocketAddr::new(ip, port));
        Ok(open.map(Reachable::looked_at).collect())
    }
}

#[cfg(test)]
#[path = "provider_tests.rs"]
mod tests;
