//! What may be reached although it is not public, because the admin of the server has said so.

use std::net::IpAddr;
use std::str::FromStr;

use ipnet::IpNet;
use url::{Host, Url};

use crate::{Place, are_neighbours, gives_out_credentials, inside, may_be_public};

const EVERY_ADDRESS: &str = "every-address";

/// The list of an admin, read once. Empty, only what is public is reached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Allowed(Vec<Entry>);

/// One thing that the list can have in it.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Entry {
    /// `192.168.0.0/16` or `10.0.0.5`: these addresses, whatever name leads there.
    Range(IpNet),
    Names(Names),
    /// `every-address`: also the addresses that are in no range.
    Every,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Names {
    /// `home.example`: that, and all names below it.
    From(String),
    /// `*.lan`: only the names below it.
    Below(String),
}

/// An entry that is none of the things that can be in the list.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error(
    "{0:?} is not a range such as 192.168.0.0/16, a name such as home.example or *.lan, or the word every-address"
)]
pub struct BadEntry(String);

/// What may be done with an address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Verdict {
    Refused,
    /// As anybody on the internet can.
    Public,
    /// It is in the server's own network, and the list opens it: without `https`, and on other ports, too.
    Opened,
}

impl Names {
    fn read(entry: &str) -> Option<Self> {
        let (name, make): (_, fn(String) -> Self) = match entry.strip_prefix("*.") {
            Some(name) => (name, Self::Below),
            None => (entry, Self::From),
        };
        let is_name = |c: char| c.is_alphanumeric() || matches!(c, '-' | '.' | '_');
        if name.is_empty() || !name.chars().all(is_name) {
            return None;
        }
        // Written as in the address of a link: small letters, and other alphabets as `xn--…`.
        let url = Url::parse(&format!("https://{name}/")).ok()?;
        match url.host()? {
            Host::Domain(name) => Some(make(without_dot(name).to_owned())),
            // `127.1` is an address, and is written as one in the list.
            Host::Ipv4(_) | Host::Ipv6(_) => None,
        }
    }

    fn has(&self, name: &str) -> bool {
        let (Self::From(top) | Self::Below(top)) = self;
        let is_below = || {
            let above = name.strip_suffix(top.as_str());
            above.is_some_and(|above| above.ends_with('.'))
        };
        match self {
            Self::From(_) => name == top || is_below(),
            Self::Below(_) => is_below(),
        }
    }
}

fn without_dot(name: &str) -> &str {
    name.strip_suffix('.').unwrap_or(name)
}

impl FromStr for Entry {
    type Err = BadEntry;

    fn from_str(entry: &str) -> Result<Self, BadEntry> {
        let range = entry.parse::<IpNet>().ok();
        let range = range.or_else(|| entry.parse::<IpAddr>().ok().map(IpNet::from));
        if let Some(range) = range {
            return Ok(Self::Range(range));
        }
        if entry == EVERY_ADDRESS {
            return Ok(Self::Every);
        }
        let names = Names::read(entry).ok_or_else(|| BadEntry(entry.to_owned()))?;
        Ok(Self::Names(names))
    }
}

impl FromStr for Allowed {
    type Err = BadEntry;

    /// Reads a list with commas. One entry that is none stops it: a server does not start with half of a list.
    fn from_str(list: &str) -> Result<Self, BadEntry> {
        let entries = list.split(',').map(str::trim);
        let entries = entries.filter(|entry| !entry.is_empty());
        entries.map(str::parse).collect::<Result<_, _>>().map(Self)
    }
}

impl Allowed {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn ranges(&self) -> impl Iterator<Item = &IpNet> {
        self.0.iter().filter_map(|entry| match entry {
            Entry::Range(range) => Some(range),
            Entry::Names(_) | Entry::Every => None,
        })
    }

    fn has_every(&self) -> bool {
        self.0.contains(&Entry::Every)
    }

    fn has_name(&self, name: &str) -> bool {
        let name = without_dot(name);
        self.0.iter().any(|entry| match entry {
            Entry::Names(names) => names.has(name),
            Entry::Range(_) | Entry::Every => false,
        })
    }

    /// How to ask for the addresses of a name, or `None` if nobody is to be asked.
    ///
    /// With a dot at the end it is the whole name. Without it a system tries the domains of its own network first,
    /// so `example.org` could become `example.org.cluster.local`.
    pub(crate) fn lookup(&self, name: &str) -> Option<String> {
        let name = without_dot(name);
        let is_whole = name.contains('.');
        let leads_somewhere = self.has_every() || self.has_name(name);
        let may_lead_there = (is_whole || name == "localhost") && self.ranges().next().is_some();
        if !(leads_somewhere || may_lead_there || may_be_public(name)) {
            return None;
        }
        Some(if is_whole {
            format!("{name}.")
        } else {
            name.to_owned()
        })
    }

    /// What may be done with `ip`, which is what the link names or what its `name` leads to. `own` is the address
    /// that this machine would ask from.
    pub(crate) fn judge(&self, ip: IpAddr, name: Option<&str>, own: Option<IpAddr>) -> Verdict {
        if gives_out_credentials(ip) {
            // A range that goes past it does not mean it.
            let is_meant = self.ranges().any(|range| *range == IpNet::from(ip));
            return if is_meant {
                Verdict::Opened
            } else {
                Verdict::Refused
            };
        }
        let place = Place::of(ip);
        let is_own_network = own.is_some_and(|own| {
            Place::of(own) == Place::Public && are_neighbours(inside(own), inside(ip))
        });
        if place == Place::Public && !is_own_network {
            return Verdict::Public;
        }
        // A name says whose machine it is. It is no reason to talk to this one, or to where nobody is.
        let by_name = matches!(place, Place::Private | Place::Public)
            && name.is_some_and(|name| self.has_name(name));
        let in_a_range = self.ranges().any(|range| range.contains(&ip));
        if in_a_range || self.has_every() || by_name {
            Verdict::Opened
        } else {
            Verdict::Refused
        }
    }
}

#[cfg(test)]
#[path = "allowed_tests.rs"]
mod tests;
