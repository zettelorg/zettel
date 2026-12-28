//! Where a provider is, as an admin of the server has entered it.
//!
//! That admin may name an address in the network of the server: a model on a machine at home is there. Nobody else
//! may enter one, or they could have the server ask what only the server can reach.

use std::fmt;
use std::net::{IpAddr, Ipv4Addr};

use url::{Host, Url};

/// The longest address.
const LONGEST: usize = 500;

/// Names that only the network of the server knows, by how they end.
const LOCAL_NAMES: [&str; 7] = [
    ".localhost",
    ".local",
    ".lan",
    ".home",
    ".home.arpa",
    ".internal",
    ".intranet",
];

/// What a request begins with: `https://api.example.org/v1`.
#[derive(Clone, PartialEq, Eq)]
pub struct Address(Url);

/// Whose machine answers, for the person whose text goes there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Somebody else's, as far as anybody can tell.
    Outside,
    /// One in the network of this server. What runs there may still pass it on.
    OwnNetwork,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum BadAddress {
    #[error("an address begins with https:// or http:// and has a name or a number after it")]
    NotAnAddress,
    #[error(
        "a name, a password, a `?` or a `#` cannot be in the address. The key goes in its own field"
    )]
    HasMore,
    #[error(
        "without https anybody on the way could read the key and the text. http:// is only for the network of \
         this server"
    )]
    NeedsHttps,
    #[error("no provider is at this address")]
    Forbidden,
}

impl Address {
    /// # Errors
    ///
    /// See [`BadAddress`], whose words never repeat what was entered.
    pub fn parse(raw: &str) -> Result<Self, BadAddress> {
        let raw = raw.trim();
        if raw.len() > LONGEST {
            return Err(BadAddress::NotAnAddress);
        }
        let mut url = Url::parse(raw).map_err(|_error| BadAddress::NotAnAddress)?;
        if !matches!(url.scheme(), "https" | "http") || url.host().is_none() {
            return Err(BadAddress::NotAnAddress);
        }
        let has_more = !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some();
        if has_more {
            return Err(BadAddress::HasMore);
        }
        let path = url.path().trim_end_matches('/').to_owned();
        url.set_path(&path);
        let address = Self(url);
        // A number is asked by nobody for its address, so it has to be looked at here.
        if address.number().is_some_and(is_never_a_provider) {
            return Err(BadAddress::Forbidden);
        }
        if address.0.scheme() == "http" && address.place() == Place::Outside {
            return Err(BadAddress::NeedsHttps);
        }
        Ok(address)
    }

    /// The scheme, the name and the port: what a person agrees to, and what a key is for.
    #[must_use]
    pub fn origin(&self) -> String {
        self.0.origin().ascii_serialization()
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }

    /// Goes by the name or the number alone, and says [`Place::Outside`] if in doubt. What a name turns out to be
    /// has to fit when somebody connects: see `network.rs`.
    #[must_use]
    pub fn place(&self) -> Place {
        let is_own = match self.0.host() {
            Some(Host::Domain(name)) => {
                let name = name.trim_end_matches('.');
                !name.contains('.') || LOCAL_NAMES.iter().any(|end| name.ends_with(end))
            }
            Some(Host::Ipv4(ip)) => is_private(ip.into()),
            Some(Host::Ipv6(ip)) => is_private(ip.into()),
            None => false,
        };
        if is_own {
            Place::OwnNetwork
        } else {
            Place::Outside
        }
    }

    pub(crate) fn url(&self) -> &Url {
        &self.0
    }

    /// `path` below this address.
    pub(crate) fn below(&self, path: &str) -> Url {
        let mut url = self.0.clone();
        url.set_path(&format!("{}/{path}", self.0.path().trim_end_matches('/')));
        url
    }

    fn number(&self) -> Option<IpAddr> {
        match self.0.host()? {
            Host::Domain(_) => None,
            Host::Ipv4(ip) => Some(ip.into()),
            Host::Ipv6(ip) => Some(ip.into()),
        }
    }
}

impl fmt::Debug for Address {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// The IPv4 address that one of IPv6 stands for, or the same one: `::ffff:127.0.0.1`, and those that a network
/// translates (`64:ff9b::/96`, `2002::/16`, `::/96`).
fn plain(ip: IpAddr) -> IpAddr {
    let IpAddr::V6(v6) = ip.to_canonical() else {
        return ip.to_canonical();
    };
    match v6.segments() {
        [0x64, 0xff9b, 0, 0, 0, 0, high, low] | [0x2002, high, low, ..] => two(high, low).into(),
        [0, 0, 0, 0, 0, 0, high, low] if high != 0 => two(high, low).into(),
        _ => v6.into(),
    }
}

fn two(high: u16, low: u16) -> Ipv4Addr {
    Ipv4Addr::from_bits(u32::from(high) << 16 | u32::from(low))
}

/// Where Amazon (`fd00:ec2::254`) and Google (`fd20:ce::254`) give out the credentials of a machine over IPv6. Both
/// look like addresses of somebody's own network.
const CREDENTIALS_V6: [[u16; 8]; 2] = [
    [0xfd00, 0xec2, 0, 0, 0, 0, 0, 0x254],
    [0xfd20, 0xce, 0, 0, 0, 0, 0, 0x254],
];

/// Where clouds give out the credentials of a machine to whoever asks from it, and what is no address of anybody.
/// Refused to the server's admin as well: an answer from there would only ever be a secret or an accident.
pub(crate) fn is_never_a_provider(ip: IpAddr) -> bool {
    match plain(ip) {
        IpAddr::V4(ip) => {
            ip.is_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_broadcast()
                || ip == Ipv4Addr::new(100, 100, 100, 200)
        }
        IpAddr::V6(ip) => {
            ip.is_unicast_link_local()
                || ip.is_unspecified()
                || ip.is_multicast()
                || CREDENTIALS_V6.contains(&ip.segments())
        }
    }
}

/// Whether nobody on the internet has this address: this machine, a home or company network, or a network of
/// private machines such as Tailscale (`100.64.0.0/10`).
pub(crate) fn is_private(ip: IpAddr) -> bool {
    match plain(ip) {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback() || ip.is_private() || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => ip.is_loopback() || ip.is_unique_local(),
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
